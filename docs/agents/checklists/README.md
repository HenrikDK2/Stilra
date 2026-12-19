# Failure checklists

Reviews catch failure modes workers didn't check. Before coding, name 3 ways your design can break and test them first. Before `DONE`, verify the matching checklist below and cite the test proving each item (must fail when the guard is removed via `bin/mutate`).

| Work | Checklist |
| --- | --- |
| Compositor, Wayland protocol, outputs, lock, greeter | [Wayland & WM](wayland-wm.md) |
| Wayland/IPC/D-Bus messages, files, share-guard, parsers | [Untrusted input and files](hostile-input.md) |
| Frames, compositing, input latency, stress, hot paths | [Performance](performance.md) |
| Panel, launcher, OSD, lock, Files, HiDPI, pixels | [Desktop UI](ui.md) |

Cross-cutting rejects live in [common rejects](rejects.md).
