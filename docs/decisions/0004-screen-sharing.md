# 0004: Screen sharing with in-house PipeWire in a portal process

2026-12-04, accepted (owner-approved design: `docs/design/screenshare/README.md`). Behavior: `docs/phase1.md` `## Screen sharing`.

## Decision

- Separate process `wm-portal` (`packages/portals/wm/wm-portal`), spawned and supervised by wm, implements `org.freedesktop.impl.portal.ScreenCast` v6 and `Screenshot` v3 and produces PipeWire video nodes. wm never talks D-Bus or PipeWire for capture.
- PipeWire in-house: native protocol codec and client-node state machine in `libs/protocol/pipewire` (pure, no fds, no syscalls, `#![forbid(unsafe_code)]`, no dependencies); socket and memory I/O in `wm-portal` through `stilra-sys` wrappers. No libpipewire, no dlopen.
- wm allocates every frame buffer: sealed memfd ring per session at the source's maximum size, created at `wm_share_v1` `buffer_pool`, never per frame. Size changes below the maximum use VideoCrop. The portal forwards fds and never writes pixels; it reads them only for thumbnails, screenshots and PickColor.
- Producer-allocated buffers: PortUpdate port info sets `SPA_PORT_FLAG_CAN_ALLOC_BUFFERS` (plus `LIVE`). On `PortUseBuffers` with `flags & SPA_NODE_BUFFERS_FLAG_ALLOC`, the portal replies `PortBuffers` carrying wm slot fds. `PortUseBuffers` without ALLOC: stream error (fail closed).
- Pacing is the portal's (arm delay, one-shot timer only while throttling); wm fills armed slots and adds no timers.
- MemFd for every consumer. DmaBuf (udmabuf over the same memfd) only for apps with `share-dmabuf = yes`; real VRAM dma-bufs with the Vulkan target (0003).
- Stock `xdg-desktop-portal` frontend, PipeWire and WirePlumber daemons, unmodified.

## PipeWire contract

Pinned: PipeWire 1.6.11, tag commit `4287f31510771fc999f8a58a024c81ca10b8d55f`. `pw_node_activation` and `spa_io_buffers` layout transcribed from `src/pipewire/private.h` at that commit (not an installed header); offsets asserted in `stilra-pipewire` tests.

- Transport: `$XDG_RUNTIME_DIR/pipewire-0`, native protocol v3.
- Versions requested: core 4, client 3, client-node 6. Core `Hello`, `Client.UpdateProperties`, `CreateObject` `client-node`. No registry: core BoundProps gives the node's global id and `object.serial` (Start reply waits for it).
- Node props: `media.class=Video/Source`, `node.name=wm-share-<id>`, `node.description=wm: <source>`, `node.driver=true`, `node.dont-reconnect=true`; no `node.autoconnect`.
- Core events handled: Info, Done, Ping (Pong), Error, RemoveId, BoundId, AddMem, RemoveMem, BoundProps.
- Client-node events handled: Transport (readfd, writefd, mem_id/offset/size of own activation in an AddMem block), SetParam, SetIO, Event, Command (Start, Pause, Suspend), PortSetParam, PortUseBuffers, PortSetIO, SetActivation (peer node id, signal eventfd, mem_id/offset/size into an AddMem block; signalfd -1 removes the peer), PortSetMixInfo. AddPort, RemovePort: refused (one fixed output port).
- Client-node methods sent: Update, PortUpdate (with `SPA_PORT_FLAG_CAN_ALLOC_BUFFERS`), SetActive(true), Event, PortBuffers.
- Formats: MemFd pod always (BGRx first; BGRA only when alpha is forced 0xFF; size 1x1..max; framerate 0/1; maxFramerate 1..output Hz). DmaBuf pod adds modifier `MANDATORY|DONT_FIXATE` {LINEAR}.
- Modifier fixation: unfixed modifier in Format → choose and allocate → re-announce EnumFormat (fixed pod first, fallbacks after) → final Format → Buffers. Consumer modifier failure drops that pod and re-announces.
- Buffers param per format: DmaBuf → dataType `1<<DmaBuf`, blocks = planes; MemFd → `1<<MemFd`, blocks 1. 4 buffers (min 2, max 8) at max size and stride.
- Meta: Header (pts, seq, CORRUPTED on drop), VideoCrop, VideoDamage (≤ 16 rects, else bbox), Cursor (metadata mode).
- Role: driving when the position io `clock.id` (activation `driver_id`) equals own node id.
- Driver cycle, mirroring `pw_impl_node`: (1) every target: status NOT_TRIGGERED, `pending` = `required`; (2) fill `SPA_IO_Position` clock (nsec, duration, rate, position); the node is its own target, so its own activation is reset in (1) and triggered in (4) like every other target (never set TRIGGERED directly: that stalls the cycle); (3) write the ready slot and HAVE_DATA into the port `spa_io_buffers`; (4) each target: atomic-decrement `pending`; at 0 and CAS NOT_TRIGGERED→TRIGGERED succeeding, set its `signal_time` and write its eventfd.
- Completion: a Transport readfd wakeup ends the cycle. A slot ready while a cycle is pending stays queued for the next cycle (newest wins; the older one returns to wm as a free slot).
- Follower (another node drives): on readfd wakeup publish the queued slot, if any, then trigger targets as in (4); never self-trigger.
- Mixes: first link only gets buffers; extra mixes none (shown as "Other viewer").
- Pause/Suspend: portal keeps wm slots and re-sends them on the next negotiation.
- Version gate: Core Info `version` string equals `1.6.11` and activation `server_version` equals the pinned `private.h` value; the portal writes `client_version` likewise. Mismatch stops the stream with reason `version`, picker shows "PipeWire version not supported". Fail closed.
- Garbage or out-of-range messages fail closed (stream error), never panic.

## Consequences

- New `stilra-sys` wrappers: `ancillary` (SCM_RIGHTS), `eventfd`, `peercred`, `SharedMapping` (bounds- and alignment-checked atomics in a foreign memfd).
- Each nixpkgs PipeWire bump: re-transcribe and diff `private.h`, update the pin here, hardware run (`docs/hardware-test.md`).
- Tests use scripted fake daemons; a real daemon only in the hardware run.
- Portal and its PipeWire code can crash or be restarted without wm; respawn backoff 1, 2, 4 … 30 s.
