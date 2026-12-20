# Stilra failure checklists

Apply these project checks in addition to the base harness checklists. Cite the test or measurement for each applicable item in the [verification handoff](../roles/runner.md).

| Work | Checklist |
| --- | --- |
| Compositor, Wayland protocol, outputs, lock, greeter | [Wayland & WM](wayland-wm.md) |
| Wayland/IPC/D-Bus messages, files, share-guard, parsers | [Untrusted input and files](hostile-input.md) |
| Frames, compositing, input latency, stress, hot paths | [Performance](performance.md) |
| Panel, launcher, OSD, lock, Files, HiDPI, pixels | [Desktop UI](ui.md) |

See [Stilra rejection examples](rejects.md) for cross-cutting cases.
