# Measure WM and panel together

Use a Debian 13 x86-64 test machine with unprivileged user namespaces, Bubblewrap, Python 3, D-Bus, Firefox ESR, Foot, Mousepad, ImageMagick, Vulkan and Mesa lavapipe with external semaphore support. Record versions, CPU allocation, host load, driver, build profile and revision. Start with [existing captures](profiling.md).

```sh
cargo build --locked --profile bench-fast --features wm/testing,stilra-sys/test-switches -p wm -p wm-bench -p panel -p files -p image-viewer
scripts/bench/multiwindow .target/bench-fast >run.jsonl 2>run.log
```

The optional second argument is a private dependency root with Debian packages extracted under `usr/` (Firefox ESR, Foot, libfcft4t64, libutf8proc3 and mesa-vulkan-drivers from backports or stable as appropriate). It must include `usr/share/vulkan/icd.d/lvp_icd.json`. Check shared library dependencies.

The wrapper isolates network, PID namespace, D-Bus, home and runtime. It mounts the fixture marker and authorizes wm-bench virtual input. Missing process_vm syscalls select benchmark-only positional SHM reads. Compare identical paths.

Use 1920×1080 at scale 1, animations enabled and two lavapipe threads. Each workspace gets a private Firefox profile showing local HTML, two Foot terminals, Mousepad, Files and Image Viewer. Require four verified groups of six windows with the panel running.

Measure ten seconds idle, 80 title commands, twelve workspace switches, moving a terminal away and back, closing and reopening it, and directional focus separately. Reject failed trials. Check application IDs, placement and final counts. Keep synthetic fallback results separate.

Repeat in alternating order with fresh sandboxes. Compare phase wall time, WM and panel CPU seconds separately and combined, endpoint PSS and switch confirmation distributions. Tick resolution limits short measurements. Confirmation includes injection and scene dumps. Software rendering, debug builds and headless tests cannot establish shipping performance, hardware GPU savings or physical latency.

## Pointer focus

Prefix the wrapper with `POINTER_FOCUS=cpu` for ten seconds idle and four 600-move trials targeting 60 Hz. Stay inside Firefox, alternate Firefox and Foot every six moves, stay inside Foot, then reverse crossings. No clicks. Record actual intervals, user/system CPU and llvmpipe worker time included in WM CPU. Run separately with `POINTER_FOCUS=wire`. Between stderr phase markers count distinct keyboard-enter serials. Expect 100 per crossing trial and zero for controls.
