# 0001: Wayland compositor, wayland-rs as the only external dependency

2026-12-04, accepted (owner directive).

## Decision

- `wm` is a Wayland compositor: window management and compositing in one process.
- Direct dependencies: workspace crates and `wayland-*` only. Transitive crates are never used directly.
- In-house: event loop, input, keymap delivery, rendering, backends, syscall wrappers.
- Unsafe only in `libs/platform/sys`, behind safe wrappers.
- Enforced by `scripts/checks/check-deps.py` in `just lint`.

## Why

Owning each layer lets us shape it for latency and footprint.

## Consequences

- Excluded: Smithay, wlroots bindings, calloop, xkbcommon, libinput, DRM/GBM/EGL crates, `libc`, `rustix`.
- Rendering is in-house software compositing; GPU composition and KMS need in-house kernel interfaces.
- Syscalls std lacks (epoll, mmap, memfd, fd passing) need unsafe in `stilra-sys`.
- Protocol correctness a library would provide is ours to verify.

Baselines for the excluded stacks: `docs/research/stack-evaluation.md`.
