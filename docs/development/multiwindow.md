# Measure WM and panel together

Use Debian 13 x86-64 with unprivileged user namespaces, Bubblewrap, Python 3, D-Bus, Firefox ESR, Foot, Mousepad, ImageMagick, Vulkan and lavapipe with external semaphores (tested Mesa 26.1.6 from backports). Record versions, CPU allocation, host load, driver, build profile and revision. Start with [existing captures](profiling.md).

```sh
cargo build --locked --profile bench-fast --features wm/testing,stilra-sys/test-switches -p wm -p wm-bench -p panel -p files -p image-viewer
scripts/bench/multiwindow .target/bench-fast >run.jsonl 2>run.log
```

The optional second argument is a dependency root that contains Debian packages under `usr/` (Firefox ESR, Foot, libfcft4t64, libutf8proc3 and mesa-vulkan-drivers). It must include `usr/share/vulkan/icd.d/lvp_icd.json`. Check shared library dependencies.

The wrapper isolates network, PIDs, D-Bus, home and runtime, mounts the fixture marker and authorizes wm-bench virtual input. Missing process_vm syscalls select benchmark-only positional SHM reads.

1920×1080, scale 1, animations on, two lavapipe threads. Headless defaults to unpaced repaint. Set `MULTIWINDOW_CLOCK=kms60` for simulated 60 Hz with VRR off. Compare matching clocks. Each workspace gets a private Firefox profile showing local HTML, two Foot terminals, Mousepad, Files and Image Viewer. Require four six-window groups and panel.

Measure ten seconds idle, 80 title commands, twelve workspace switches, moving a terminal away and back, closing and reopening it, and directional focus separately. Reject failed trials. Compare application IDs, geometry, commits and final counts. Frame deltas include settling after timing. Separate synthetic results.

Alternate runs in fresh sandboxes. Compare phase wall time, WM and panel CPU seconds separately and combined, endpoint PSS and switch confirmation distributions. Tick resolution limits short measurements. Confirmation includes injection and scene dumps. Software rendering, debug builds and headless tests cannot establish shipping performance, hardware GPU savings or physical latency.

## Pointer focus

Prefix the wrapper with `POINTER_FOCUS=cpu` for ten seconds idle and four 600-move trials targeting 60 Hz. Stay inside Firefox, alternate Firefox and Foot every six moves, stay inside Foot, then reverse crossings. No clicks. Record actual intervals, user/system CPU and llvmpipe worker time included in WM CPU. Run separately with `POINTER_FOCUS=wire`. Use `python3 scripts/bench/multiwindow_wire.py run.log` to verify 100 alternating keyboard-enter serials per crossing trial and zero for controls.
