# Upstream pins

Keep hand-written upstream formats in step with their releases. Stilra hand-writes a few upstream formats instead of linking the C library. Each is listed in
[`nix/upstream-pins.toml`](../../nix/upstream-pins.toml) with the release it was written against
(`pinned`), the oldest it accepts (`min`) and the newest a live run passed with (`verified`).

| Pin | Code | Risk |
|---|---|---|
| PipeWire shared-memory ABI | `libs/protocol/pipewire/src/abi.rs` | a changed layout kills screen sharing |
| XKB keymap text and keysym table | `libs/platform/keymap` | wrong keys after a layout update |

The PipeWire client stays in-house by owner decision; its only version-sensitive part is the
node-activation layout version, guarded by an exact check, the drift run and a notification.

Formats that are negotiated or frozen are not pinned: Wayland, X11 and D-Bus versions, the Pulse
native protocol, the GTK icon cache (major 1) and the Unicode data (fetched by hash).

## Layers

- **Fast tier** (`stilra-dev check-pins`, every dev push): `pinned` must equal flake.lock's
  nixpkgs release (patch for PipeWire, minor for XKB). A `nix flake update` that moves one fails
  here with the versions named.
- **Drift** ([upstream-drift.yml](../../.github/workflows/upstream-drift.yml), daily): the
  toplevel evaluation, the ScreenCast journey and the xkbcli keymap comparison run with nixpkgs
  overridden to nixos-unstable and the latest stable release. A failure opens or updates an issue
  per channel.
- **Install time**: the NixOS module warns when the system's PipeWire is outside `min` to
  `verified`.
- **Runtime**: when the portal refuses a stream for a version or layout reason, the user gets a
  "Screen sharing failed" notification naming the PipeWire release.

## Updating a pin

1. Read the upstream changes between the pinned and the new release for the structures the code
   mirrors (for PipeWire: `spa/node/io.h`, `pipewire/private.h` activation and the client-node
   protocol).
2. Update the code and its constants (`PIPEWIRE_VERSION`, `MIN_PIPEWIRE_VERSION`), then `pinned`
   and, if older releases no longer work, `min`.
3. Run the ScreenCast journey (`-p stilra-portal --test journey_portal_cast_stream`) or
   `-p stilra-keymap --test layouts` in `nix develop .#ci`.
4. Set `verified` to the newest release that passed, then `stilra-dev check-pins`.

When only the drift run fails, a newer upstream than flake.lock broke: fix the code first, raise
`verified` once the drift run passes, and close the issue.
