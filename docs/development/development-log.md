# Development log

Record internal changes with purpose, affected area and verification. Keep recent entries brief; Git retains older history. Follow [documentation maintenance](documentation.md).

## 2026-12-14 — DE reliability audit

Audited desktop components outside WM.
Copy walkers verify opened inputs and strip special modes. Cleanup claims and
verifies entries, retaining failed recovery; moves preserve removable-media sync.
Scoped archive aborts permit retry; job cancellation stays final. Cancellation
advances with output; shutdown force-cancels helpers bound to their worker.
Keyring callbacks retain their exchange; drained buses disarm writes. Clipboard
transfers are cancellable and retry interrupted writes. Icon searches preserve
progress; linked theme and thumbnail indexes use bounded regular reads. Aligned
drawing, UI state and test helpers with lint limits.

Repeated reviews cover recovery. Corrected Seek and Task Manager fixtures.
Focused regressions pass; full desktop and hardware validation remain separate.

## 2026-12-14 — WM stress optimization
## 2026-12-14 — WM reliability

Security-context listeners validate their socket role and retire failed registrations. Acquire fences survive descriptor failures and unsupported planes. Geometry combines offsets before saturation; virtual scrolling supplies continuous and bounded discrete metadata.

Xwayland transfers unregister on completion, failure, expiry and reset; expired requests receive refusals. Restored clipboard text uses the authorized native owner without X-text feedback. Private portal attachment precedes child launch, allowing failed attachment to retry without a degraded companion.

HDR resources are prepared before changing the active session. Device/input owners and callback cookies survive replacement; blobs are owned during construction. Old framebuffer, dumb-buffer and cursor owners retire after a successful blocking modeset. Color restoration follows successful signaling writes, including metadata writes before a modeset.

Foreign parents track all imports and children through reparenting, role reuse and teardown. DND offers own terminal completion after the input grab ends; unexpected destination loss cancels unfinished modern drops once while preserving legacy rules.

Shared input holds retain independent hardware, routed and virtual sources. IME forwarding and focused pass copies share delivery evidence. Focus changes clear logical keys; abandoned X queues close matched releases, and overflow drains delivery without erasing source holds. Reset cancels drags, restores overrides and clears decoder gestures; unplug retires sources before ID reuse. Button scrolling closes its press. Key-caused modifier publication follows delivery, with historical masks retained for queued keys and standalone updates kept immediate.

Idle notifications start their minimum timeout at creation. Deadline addition saturates; lifecycle cleanup retires dead observers. Centralized transitions honor [inhibitor creation timing](../usage/session.md#idle-and-power) and preserve notification alternation.

Default to normal priority; record rejected SIGXCPU demotions. Kernel execution remains pending. Dedicated test modules preserve real deadlines; corrected kernel/credential test lint without exemptions.
Copier selection and advertised capabilities refresh together; old-copy errors identify their device. Renderer changes retry eligible current GPU buffers while preserving newer queued content and atomic subsurface updates.

Regressions cover these owners and [capture privacy](../usage/capture.md#screen-sharing). Native CI passes published WM/component suites, including operations restricted locally. Baselines are unchanged; logs record Vulkan skips and physical scanout remains unverified. Earlier optimization evidence remains in [profiling](profiling.md) and Git.
