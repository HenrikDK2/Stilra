# The resource and latency floor for `wm`

**Decision scope, 4 December 2026.** Phase 1 is a Rust Wayland compositor with in-house policy, event loop and backends. The open transport choice is wayland-rs with its Rust backend, wayland-rs with system libwayland, or an in-house wire implementation. X11, wlroots and Smithay supply reference measurements. **MEASURED** means observed here, **CITED** means upstream behavior or status, and **INFERRED** marks an engineering estimate.

**For Fable.** The Rust-backend registry server occupied **605 KiB PSS**, woke zero times in each 30 s idle sample, and reached a verified client bind in **0.832 ms** median. System libwayland reduced the executable by **53,248 B**, increased median PSS by **33 KiB** and added two mapped files. A rotating-buffer software copy at the target resolution cost **1.893 ms median, 2.781 ms p99**. These measurements establish separate budgets for transport and painting. Neither server floor includes a rendered frame.

## 1. Measured reference baselines

All tables use the same NixOS x86_64 host, kernel **7.3.7-cachyos-lto**, Ryzen 7 5800X3D (**8 cores / 16 threads**, 96 MiB L3) and RX 7900 XTX. Nix 2.35.6, nixpkgs `478c831`, Mesa 26.3.1, rustc 1.99.1. The developer's 5120×1440@120 output remained under KDE. All display sockets used private scratch runtime directories or a separate cookie-authenticated Xvfb with TCP disabled. GPU rendering used the render node. No physical seat or KMS output was taken.

**Stack key used in the tables**

- **X / X−GLX** — Xvfb 21.1.25, 1280×720×24, separate x11rb 0.14.0 `simple_window_manager` using RustConnection, xterm 412, no compositor. X−GLX disables the server's GLX extension. This removes functionality for GLX clients. Both variants ran xterm.
- **P / G** — Cage 0.3.1, wlroots 0.20.2 headless, one 1280×720 output, foot 1.28.0 with one render worker. P uses pixman 0.46.4. G uses Mesa GLES on radeonsi. Cage is a C implementation and measures library/backend costs without a Rust wrapper.
- **S-sw / S-gpu** — unmodified smallvil 0.1.0 at Smithay commit `57e6972863`, winit Wayland/EGL/GLES, inside P or G respectively. Mesa reported llvmpipe over P and radeonsi over G. The inner output reported 1272×688 at nominal 60 Hz. The Cage host and terminal each have a separate row. Smallvil uses `backend_winit`, `wayland_frontend`, `desktop` with defaults off. Both Rust applications used release, fat LTO, one codegen unit, abort-on-panic and stripped symbols. [smallvil manifest and source](https://github.com/Smithay/smithay/tree/57e69728632a5bff49a1f278d5fc1559e847e57e/smallvil)

### Working set and idle CPU

**MEASURED · 5800X3D / RX 7900 XTX · kernel 7.3.7 · stack versions and backends X through S-gpu above.** Three fresh sessions per row, one terminal running `sleep`, two seconds to settle, then ≥30 s. Slashes give min/median/max. One value means equality at the precision shown. SOs are unique real paths mapped at sample time, with their full file lengths summed. RSS and PSS come from `smaps_rollup`. CPU ticks include all threads (100 ticks/s). CS counts are the leader's voluntary and involuntary context switches from `status`, a proxy for wakeups. The strip-all size comes from a scratch copy of the running ELF. Actual packaged sizes are also retained. [Raw sizes](raw/sizes.tsv)

| Stack | Process | strip-all B | mapped SOs / MiB | RSS MiB | PSS MiB | CPU ticks | voluntary CS | involuntary CS |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| X | Xvfb | 2166616 | 41 / 210.17 | 116.63/116.74/116.76 | 22.63/22.63/22.66 | 0 | 0 | 0 |
| X | wm | 500688 | 3 / 2.81 | 2.38/2.38/2.39 | 0.58 | 0 | 0 | 0 |
| X | xterm | 974848 | 29 / 10.30 | 12.78/12.83/12.99 | 4.35/4.35/4.40 | 0 | 0 | 0 |
| X−GLX | Xvfb | 2166616 | 33 / 21.84 | 18.86/18.88/18.89 | 9.57/9.57/9.62 | 0 | 0 | 0 |
| X−GLX | wm | 500688 | 3 / 2.81 | 2.38 | 0.57 | 0 | 0 | 0 |
| X−GLX | xterm | 974848 | 29 / 10.30 | 12.71/12.82/12.82 | 4.31/4.33/4.43 | 0 | 0 | 0 |
| P | cage | 71776 | 50 / 18.28 | 13.78/13.87/13.93 | 5.98/6.71/6.75 | 0 | 0 | 0 |
| P | foot | 503448 | 23 / 12.36 | 29.59/29.62/29.63 | 14.89/16.24/16.27 | 0 | 0 | 0 |
| G | cage | 71776 | 72 / 279.39 | 163.59/163.59/163.66 | 35.03/35.04/35.05 | 0 | 0 | 0 |
| G | foot | 503448 | 23 / 12.36 | 26.08/26.09/26.09 | 11.02/11.05/11.11 | 0 | 0 | 0 |
| S-sw | cage | 71776 | 50 / 18.28 | 20.73/20.75/20.86 | 9.02/9.39/10.24 | 1125/1128/1129 | 2333/2338/2340 | 1046/1301/2484 |
| S-sw | smallvil | 5567088 | 42 / 267.23 | 187.39/187.47/191.88 | 59.18/59.60/65.27 | 815/822/827 | 6424/6677/6699 | 574/575/602 |
| S-sw | foot | 503448 | 23 / 12.36 | 24.35/24.39/24.45 | 8.36/8.85/10.19 | 0 | 0 | 0 |
| S-gpu | cage | 71776 | 72 / 279.39 | 158.19/158.30/158.36 | 27.42/29.15/29.46 | 21/22/22 | 5599/5600/5601 | 101/106/136 |
| S-gpu | smallvil | 5567088 | 42 / 267.23 | 159.06/159.12/159.49 | 30.76/34.36/34.41 | 37/37/38 | 8126/8166/8203 | 138/152/195 |
| S-gpu | foot | 503448 | 23 / 12.36 | 24.33/24.35/24.46 | 8.34/8.38/8.81 | 0 | 0 | 0 |

**MEASURED · same host, kernel and stack versions.** Totals sum simultaneous PSS and process CPU within each trial. CPU is percent of one logical CPU. The paint workload alternates a terminal background clear targeting 120 updates/s. These are three 10 s intervals after settling, with X requesting 180×50 characters and Cage maximizing foot. The producer's CPU is excluded. No presented-frame rate was inferred from submitted updates.

| Stack, including terminal | idle PSS MiB | idle CPU % | paint CPU % | paint PSS MiB | paint read/write B |
| --- | --- | --- | --- | --- | --- |
| X | 27.55/27.56/27.64 | 0.00 | 1.40/1.50/1.50 | 26.19/27.79/27.87 | 0 / 0 |
| X−GLX | 14.45/14.47/14.62 | 0.00 | 1.40/1.50/1.50 | 14.61/14.64/14.80 | 0 / 0 |
| P | 20.87/22.96/23.02 | 0.00 | 11.99/12.09/12.19 | 22.95/23.04/23.13 | 0 / 0 |
| G | 46.07/46.08/46.15 | 0.00 | 12.59/12.69/12.89 | 46.00/46.14/46.15 | 0 / 0 |
| S-sw | 76.97/77.42/85.69 | 64.79/64.99/65.05 | — | — | — |
| S-gpu | 66.57/71.84/72.68 | 1.93/1.97/2.00 | — | — | — |

In the one additional **5120×1440** pixman pilot, the virtual output accepted a 120 Hz custom mode. During one second of requested painting, foot used **100.2% CPU** and **65.5 MiB PSS**, Cage used **0 ticks** and **30.5 MiB PSS**. That is a short observation of terminal workload saturation, with no count of displayed frames. The scope change ended the baseline series. [Raw pilot](raw/baseline/pixman-wide-pilot.jsonl)

Smallvil's demo requests another redraw at the end of each redraw, submits whole-output damage and sends frame callbacks. This explains why the nested demo continued working with an idle terminal. Its CPU result includes both its scheduling policy and the EGL backend supplied by the host. [Demo repaint loop](https://github.com/Smithay/smithay/blob/57e69728632a5bff49a1f278d5fc1559e847e57e/smallvil/src/winit.rs)

### Startup and I/O

**MEASURED · same 5800X3D, RX 7900 XTX, kernel 7.3.7 and X/P/G/S versions above.** Ten untraced starts and three separate `strace -D -ff -e trace=openat` starts per configuration. Each time begins before spawning that process. Readiness meant a successful root property query for Xvfb, the root SubstructureRedirect mask for the X WM, a named X window for xterm, a successful registry inspection for a Wayland server, or a terminal child appearing for foot. Ready times for children start after their parent is ready. Read/write bytes are the kernel's storage-accounting counters at ready. The traced columns count attempted opens, including repeats and failures. The tree column includes threads and children up to that checkpoint when available.

| Stack | Process | ready ms | read B | write B | openat calls (leader) | openat calls (tree) |
| --- | --- | --- | --- | --- | --- | --- |
| X | Xvfb | 39.75/40.23/41.30 | 0 | 20480 | 528 | 614 |
| X | wm | 1.06/1.10/1.37 | 0 | 0/0/4096 | 7 | 7 |
| X | xterm | 9.06/9.18/9.40 | 0 | 4096 | 217/218/219 | 217/219/219 |
| X−GLX | Xvfb | 17.42/17.90/18.60 | 0 | 20480/20480/24576 | 167 | 253 |
| X−GLX | wm | 1.00/1.07/1.09 | 0 | 0/0/4096 | 7 | 7 |
| X−GLX | xterm | 7.63/9.06/9.39 | 0 | 4096 | 217/219/219 | 218/219/219 |
| P | cage | 8.25/8.64/9.72 | 0 | 4096/4096/8192 | 431 | 462 |
| P | foot | 15.41/15.48/16.74 | 0 | 0/0/4096 | 504 | 525/526/541 |
| G | cage | 43.97/45.63/46.02 | 0 | 8192/12288/12288 | 1025 | 1065 |
| G | foot | 15.44/16.04/16.77 | 0 | 0/0/4096 | 11/504/504 | 15/524/527 |
| S-sw | cage | 10.40/11.28/11.51 | 0 | 4096/4096/8192 | 431 | — |
| S-sw | smallvil | 117.32/117.40/117.54 | 0 | 49152 | 520 | — |
| S-sw | foot | 58.73/62.12/77.39 | 0 | 0/0/4096 | 504 | — |
| S-gpu | cage | 46.06/47.16/49.76 | 0 | 8192/12288/12288 | 1027 | — |
| S-gpu | smallvil | 67.79/68.43/71.51 | 0 | 49152 | 648 | — |
| S-gpu | foot | 44.21/45.03/45.36 | 0 | 0/0/4096 | 4/504/504 | — |

All components had zero storage read/write deltas during the idle samples. Most startup reads came from cache. Logged diagnostics and filesystem metadata can generate writes. The low outliers for traced foot opens show that the child-appearance checkpoint can precede completion of initialization. These counts do not measure unique successfully opened filenames.

### Input to damage or virtual pixels

**MEASURED · same 5800X3D / RX 7900 XTX, kernel 7.3.7, virtual outputs and versions above.** Three private sessions × 30 keys per endpoint. A terminal child in raw tty mode alternated a solid color on every key. XTest timestamps start just before issuing the fake key. The endpoint polls a pixel in the target X window with XGetImage. For Wayland, timestamps start with wtype's virtual-keyboard press request. One test pairs each press with foot's first large damage request. A separate observer copies an 8×8 region on damage and timestamps receipt of the changed output pixel. Nested cases inject and observe on the **outer** host. They include two compositors. The readback probe verified 30 alternating transitions after the initial color. [Input and timing code](raw/latency.py) · [Output capture](raw/pixel.c)

| Stack | Endpoint | samples | min / median / max ms | p95 ms |
| --- | --- | --- | --- | --- |
| X | XGetImage pixel | 90 | 0.200/0.226/0.725 | 0.271 |
| X−GLX | XGetImage pixel | 90 | 0.171/0.226/0.718 | 0.432 |
| P | foot damage request | 90 | 2.136/2.381/3.944 | 2.641 |
| P | outer output pixel | 90 | 2.420/2.670/4.212 | 2.888 |
| G | foot damage request | 90 | 2.157/2.397/3.543 | 2.548 |
| G | outer output pixel | 90 | 2.692/2.987/4.194 | 3.432 |
| S-sw | outer output pixel | 90 | 51.235/75.729/87.419 | 82.327 |
| S-gpu | outer output pixel | 90 | 32.542/40.097/48.319 | 48.057 |

Xvfb memory readback, client damage and captured compositor output are three different endpoints. The P/G damage medians differ by 0.016 ms, well inside the sample spread. The much longer nested pixel times matter for automated-test timeouts. None measures switch actuation, libinput delivery, KMS scanout or panel response.

### Architecture and ecosystem

**CITED / INFERRED.** For a client repaint in response to ordinary input, the counts below are *logical user-process handoffs*. Kernel entry, GPU execution and wakeup scheduling are separate. A handoff can be batched, queued or serviced on another core. It does not imply a fixed number of context switches. [Wayland architecture](https://wayland.freedesktop.org/docs/book/Architecture.html) · [X Present specification](https://cgit.freedesktop.org/xorg/proto/presentproto/tree/presentproto.txt)

| Path | Common sequence after kernel input | Buffer work before scanout |
| --- | --- | --- |
| X11 uncomposited | X server → client → X server, two handoffs. A grabbed WM shortcut instead goes to the WM, which requests focus/geometry from the server. Ordinary typing bypasses the WM. | Core X drawing can update server memory directly. DRI3/Present can flip an eligible buffer or copy it. No compulsory scene-composition pass. |
| X11 composited | X server → client → X server → separate compositor on damage → X server for presentation, typically four. | Redirected window pixmaps feed one scene render. Sampling or blitting depends on driver and damage. Fullscreen unredirect can bypass this path. |
| Wayland composed | Compositor → client → compositor, two. A compositor-owned binding can change focus/policy locally. | Import shm or dmabuf, sample visible surfaces and write an output buffer. GLES can sample an imported texture with zero CPU pixel copies. A GPU pass and synchronization still cost time. |
| Wayland direct scanout | Same two handoffs for new client content. The compositor submits the client's framebuffer to KMS. | Zero scene-composition passes when buffer, format/modifier, size, transform, plane arrangement and synchronization permit the atomic commit. Cursor/overlay planes can help. Effects, overlap or import failure can reinstate composition. |

X Present advertises copy/flip capabilities and asynchronous presentation. Xorg amdgpu exposes TearFree and conditional VariableRefresh. Wayland's tearing-control hint lets a client request async presentation. The compositor decides whether to honor it and the DRM driver must accept the requested atomic async flip. VRR changes the interval until refresh within display limits. Tearing permits a buffer change during a scan. These mechanisms have different visible effects. Scheduling the repaint near vblank leaves more time to incorporate input, but missing the deadline can add another refresh period (**8.33 ms at 120 Hz**). None of these policies follows automatically from the protocol choice. [AMDGPU driver manual](https://man.archlinux.org/man/extra/xf86-video-amdgpu/amdgpu.4.en) · [Tearing-control XML](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/main/staging/tearing-control/tearing-control-v1.xml) · [DRM KMS](https://docs.kernel.org/gpu/drm-kms.html) · [Sway repaint timing](https://raw.githubusercontent.com/swaywm/sway/master/sway/sway-output.5.scd)

**CITED, checked 2026-12-04.** Plasma 6.8 retired its X11 login session. Mutter 50 removed the X11 backend and gnome-session 50 dropped X11 sessions. GTK deprecated its X11 backend in 4.18 and announced the intention to remove it in GTK 5. Qt 6.12 continues to document xcb and Wayland platform plugins. X.Org issued fixes for X server 21.1.25 and Xwayland 24.1.14 in October 2026. Xwayland runs an X server as a Wayland client. Rootless integration adds X window management, selection and focus coordination to the compositor's workload. [KDE](https://kde.org/announcements/plasma/6/6.8.0/) · [Mutter NEWS](https://github.com/GNOME/mutter/blob/50.0/NEWS) · [gnome-session NEWS](https://github.com/GNOME/gnome-session/blob/50.0/NEWS) · [GTK](https://blogs.gnome.org/gtk/2025/02/) · [Qt](https://doc.qt.io/qt-6/qpa.html) · [X.Org maintenance](https://www.x.org/SecurityPage/) · [Xwayland architecture](https://wayland.freedesktop.org/docs/book/Xwayland.html)

Smithay's latest published version was 0.7.0 (2025-06-24). The measured checkout is from 2026-12-01. niri 26.04 and cosmic-comp 1.11.0 use Git dependencies on Smithay. Its pre-1.0 API and downstream revision pins make upgrades an integration task. Its feature set covers DRM/GBM, udev, libinput, libseat, winit and X11 backends, GL and pixman. No standalone `backend_headless` feature appeared in the inspected manifest. A compositor can build an in-memory output or nest under an isolated host. Published handlers include virtual keyboard, presentation-time, layer-shell, DRM lease and linux-drm-syncobj explicit sync. No tearing-control handler was found in the pinned source. A compositor can implement the staging protocol separately. Library helpers only reach clients when the compositor advertises and services the global. Smallvil advertised eight globals, with no virtual keyboard or presentation-time. Cage exposed virtual input, screencopy and presentation feedback in the observed sessions. [Published handlers](https://docs.rs/smithay/0.7.0/smithay/wayland/) · [Pinned feature manifest](https://github.com/Smithay/smithay/blob/57e69728632a5bff49a1f278d5fc1559e847e57e/Cargo.toml) · [DRM plane eligibility](https://github.com/Smithay/smithay/blob/57e69728632a5bff49a1f278d5fc1559e847e57e/src/backend/drm/compositor/mod.rs) · [niri](https://github.com/niri-wm/niri/blob/v26.04/Cargo.toml) · [COSMIC](https://github.com/pop-os/cosmic-comp/blob/epoch-1.11.0/Cargo.toml) · [Captured registry](raw/baseline/smallvil-gpu-wayland-1.globals)

The original wlroots-rs project is archived. A different project publishes **wlr-sys 0.20.2** and a safe wrapper **wlr 0.20.37**, both matching the measured wlroots minor. Raw bindings leave pointer lifetime, listener unlinking and callback teardown to the application. Safe wrapper coverage and version compatibility need checking per feature. Cage's numbers cannot quantify that wrapper's Rust code size. x11rb's RustConnection lets a WM use safe typed X requests. The alternative XCBConnection calls libxcb through FFI. Smallvil uses two application-level unsafe blocks in this checkout, for mutable event-source access and process environment mutation, alongside native code below the library boundary. [Archived bindings](https://github.com/swaywm/wlroots-rs) · [Current bindings](https://github.com/quinnjr/wlroots-sys) · [Raw bindings API](https://docs.rs/wlr-sys/0.20.2/wlr_sys/) · [x11rb](https://docs.rs/x11rb/0.14.0/x11rb/) · [Smallvil source](https://github.com/Smithay/smithay/tree/57e69728632a5bff49a1f278d5fc1559e847e57e/smallvil/src)

## 2. The wayland-rs-only path

### Dependencies and maintenance

**CITED, checked 2026-12-04.** Latest non-yanked stable registry versions were `wayland-server 0.31.14`, `wayland-client 0.31.15`, `wayland-backend 0.3.17`, `wayland-protocols 0.32.13`, `wayland-protocols-misc 0.3.12`, `wayland-scanner 0.31.11` and `wayland-sys 0.31.11`. The unarchived upstream repository showed activity on December 2. The server and client crates select their respective system backends via independent features. Cargo feature unification can enable one through a different dependent. The audited nested-system profile deliberately enables both. The core crates supply typed objects, transport and dispatch. The project still owns shell semantics, input and rendering. [Upstream](https://github.com/Smithay/wayland-rs) · [Backend selection](https://docs.rs/wayland-backend/0.3.17/wayland_backend/) · [Registry versions and dates](raw/wayland-releases.txt)

**MEASURED · x86_64 Linux on the 5800X3D, kernel 7.3.7, rustc 1.99.1 · no renderer.** Counts are unique resolved package/version pairs excluding `wm`, including proc macros and build dependencies, with dev dependencies and other targets excluded. Each cell gives **crates / crates containing an unsafe token**. Counts include the explicitly listed direct crates. The server floor uses stable xdg-shell. Stable presentation-time is in the same protocol crate. The protocol-suite profiles add virtual-keyboard through `wayland-protocols-misc`. Each has a separate full tree, with Cargo's `(*)` identifying an already expanded subtree.

| Dependency profile | Rust backend | System backend | Benefit from disabling defaults on all direct Wayland crates |
| --- | --- | --- | --- |
| Server + stable protocols, measured floor | [19 / 14](raw/trees/server-rust-on.tree) | [27 / 20](raw/trees/server-system-on.tree) | 0 crates |
| Server + stable and misc protocols | [20 / 14](raw/trees/protocol-server-rust-on.tree) | [28 / 20](raw/trees/protocol-server-system-on.tree) | 0 crates |
| Client + stable and misc protocols | [20 / 14](raw/trees/client-rust-on.tree) | [25 / 18](raw/trees/client-system-on.tree) | 0 crates |
| Nested compositor, both sides and both protocol crates | [21 / 15](raw/trees/nested-rust-on.tree) | [29 / 21](raw/trees/nested-system-on.tree) | 0 crates |

All eight defaults-off trees had the same edges as their defaults-on counterpart after normalizing the scratch path. Turning off direct defaults preserves the explicitly selected client/server features and the transitive crates' own requirements. The nested Rust graph includes `rustix` and `linux-raw-sys`. Both sides can use safe public Wayland APIs with no direct declaration of either. The system graph adds the Rust `libc` crate among others. Even the Rust backend builds `wayland-sys` metadata and scanner/build tools. Its measured server maps no libwayland. [All 16 trees](raw/trees/) · [Locked direct manifest](raw/floor/Cargo.toml)

For **both sides together**, the Rust graph has unsafe tokens in **bitflags, cc, find-msvc-tools, linux-raw-sys, memchr, proc-macro2, rustix, shlex, smallvec, unicode-ident, wayland-backend, wayland-client, wayland-scanner, wayland-server and wayland-sys**. System adds **dlib, libc, libloading, log, memoffset and scoped-tls** to that list. The TSV gives exact versions, graph membership for the measured and nested builds, token counts and an example source file. The audit lexed all packaged Rust files, skipping string literals and comments. An unsafe function signature, a quoted identifier in a macro, a test module and cfg-gated Windows code can contribute. Generated expansion, assembly, standard library and C code need separate review. This measures source exposure, not reachable unsafe operations or vulnerabilities. The lexer is a separate audit tool. [Crate-by-crate audit](raw/crate-audit.tsv) · [Lexer](raw/unsafe_scan.rs)

### Executable floor

**MEASURED · 5800X3D / kernel 7.3.7 · wayland-server 0.31.14, protocols 0.32.13, backend 0.3.17 · private Unix socket, no renderer.** The same release source creates a `Display`, listens on `wm-floor`, advertises version 1 of `wl_compositor`, `wl_shm` and `xdg_wm_base`, announces ARGB8888 and XRGB8888 on shm bind, and dispatches and flushes clients. It has no surface implementation, terminal, input device or framebuffer. A private client verifies all three names, binds all three and checks both shm formats. Connect and verified-ready times are min/median/max over **12 fresh starts** per backend. Idle samples are **3 × 30 s**, after the discovery client disconnects. Separate strace runs count openat calls at verified ready. [Stub](raw/floor/src/main.rs) · [Probe](raw/floor_bench.py)

| Server | ELF B | shared files / MiB | idle RSS KiB | idle PSS KiB | connect ms | verified ready ms | read / write B | openat | idle ticks / voluntary / involuntary CS |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| rust | 484184 | 3 / 2.812 | 2316/2316/2320 | 603/605/609 | 0.662/0.700/1.450 | 0.769/0.832/1.609 | 0 / 0 | 7 | 0 / 0 / 0 |
| system | 430936 | 5 / 3.019 | 2540/2540/2544 | 638/638/642 | 0.837/0.893/1.087 | 0.968/1.044/1.254 | 0 / 0 | 15 | 0 / 0 / 0 |

The Rust server mapped the loader, glibc and libgcc_s. System libwayland 1.26.0 added libwayland-server and libffi. Counting each executable and its mapped files at their full lengths yields **3,432,384 B** for Rust and **3,596,424 B** for system. Incremental installation cost depends on what the rest of the DE already ships. Both builds had zero idle storage I/O and zero observed context-switch deltas. [Rust mappings](raw/measurements/wm-rust.libs) · [System mappings](raw/measurements/wm-system.libs)

**CITED / MEASURED.** `ListeningSocket` and `Display` implement `AsFd`. The latter exposes the backend's aggregate poll descriptor. The public crates supply `accept`, `insert_client`, `dispatch_clients` and `flush_clients`. They do not expose a general event multiplexer for application fds. Stable std has fd ownership types. The fixture supplies a small Linux x86_64 wrapper over the native `epoll_create1`, `epoll_ctl` and `epoll_wait` ABI, with infinite timeout, level triggering and EINTR retry. The native libc ABI is present without a Rust libc dependency. On wake it drains accepts, dispatches clients and flushes. A full loop also needs fair work limits, input/hotplug/frame deadlines and writable-interest/backpressure handling. [Display implementation](https://github.com/Smithay/wayland-rs/blob/05196740da57e41b60a9e9f8e35079e9bd29b89a/wayland-server/src/display.rs) · [Measured epoll code](raw/floor/src/epoll.rs)

### Message cost

**MEASURED · same host, kernel and backend versions · private Unix stream, no renderer.** Persistent Python wire client, 50 warmup round trips, then 500 serial `wl_display.sync` requests × three fresh processes. Timing includes transmission, scheduling, callback done, delete_id and client parsing. A separate std-only one-client control reads the same fixed-size request and writes the same fixed reply. It has no registry, validation, fd transport or object lifetime tracking. Allocation instrumentation was a separate release build with a counting Rust global allocator, three trials.

| Transport | samples | min / median / max µs | p99 µs | Rust alloc calls / 1,000 syncs |
| --- | --- | --- | --- | --- |
| rust | 1500 | 21.41/21.89/60.37 | 35.72 | 2000 |
| system | 1500 | 21.41/22.89/78.15 | 37.86 | 0 |
| fixed reply | 1500 | 16.37/17.88/48.27 | 26.13 | — |

A second instrumented build initialized one region and handled `wl_region.add(x,y,width,height)`. Over **10,000 scalar requests**, dispatched in 100 batches with a sync fence each, the incremental number of Rust allocations above the matched 100-fence control was **zero on both backends in all three trials**. The Rust backend did allocate twice per standalone sync in this setup. Sync creates and destroys a callback object. The table counts Rust allocations only. The next experiment also observes libwayland's native allocation path. The approximately 1 µs difference between backend medians is smaller than the within-backend tail variation. The fixed reply saves about 4–5 µs at the median in this harness. It establishes a comparison point for IPC, not a predicted gain on a real input event. [Allocation observations](raw/measurements/scalar.jsonl) · [Control source](raw/transport_control.rs)

**MEASURED across the native boundary.** A separate glibc interposer counted calls to public malloc, calloc and realloc in the private scalar probe. Over 100 sync fences alone it counted **200 calls for Rust and 600 for system**. Adding 10,000 four-integer region requests produced **200 and 10,600 calls**, respectively, in each of three trials. That is **zero additional allocator calls per scalar request for Rust and one for system libwayland** on this workload. The interposer cannot see hidden allocator entry points, custom pools or raw mmap. This counts calls, not live bytes or time per call. [Raw native counts](raw/measurements/scalar-tap.jsonl) · [Interposer](raw/alloc_tap.c)

**CITED.** In the Rust backend, a buffered Unix socket feeds an object lookup and signature-based decoder. `Message.args` uses `SmallVec` with four inline argument slots. Longer argument lists can spill. The wire reader materializes owned strings and arrays, fd-bearing sends can allocate ancillary storage, and the socket begins with 4 KiB input and output buffers. Backend state uses `Arc<Mutex<State>>`. Dispatch drops the state lock around user callbacks and reacquires it. The high-level server parses a typed request and invokes the application's `Dispatch` impl. `DataInit::init` allocates an Arc for a new resource's user data. These are specific opportunities for specialization. They do not impose one allocation on every message. [Argument representation](https://github.com/Smithay/wayland-rs/blob/72f7fe0d9e99cb720ed57ade0c3077aec533b6ab/wayland-backend/src/protocol.rs) · [Decoder](https://github.com/Smithay/wayland-rs/blob/72f7fe0d9e99cb720ed57ade0c3077aec533b6ab/wayland-backend/src/rs/wire.rs) · [Socket buffers and fds](https://github.com/Smithay/wayland-rs/blob/72f7fe0d9e99cb720ed57ade0c3077aec533b6ab/wayland-backend/src/rs/socket.rs) · [Server poll/dispatch](https://github.com/Smithay/wayland-rs/blob/72f7fe0d9e99cb720ed57ade0c3077aec533b6ab/wayland-backend/src/rs/server_impl/common_poll.rs) · [Typed resource dispatch](https://github.com/Smithay/wayland-rs/blob/05196740da57e41b60a9e9f8e35079e9bd29b89a/wayland-server/src/dispatch.rs)

## 3. The zero-dependency wire path

**INFERRED planning estimate.** For one engineer familiar with Linux IPC and Wayland, allow approximately **7–16 engineer-weeks** for a reviewed Linux-only transport and generator spanning the server plus its client-side nested connection. This assumes pinned upstream XML, selected core/xdg protocols, a single event thread and integration tests against an independent implementation. Rendering, input policy, seat management and complete shell behavior are additional work. The estimates below describe engineering scope. No complete in-house transport was timed or sized.

| Work item | Estimate | What has to hold |
| --- | --- | --- |
| Socket codec and fd transport | 2–4 weeks | Eight-byte native-endian header, object ID, size/opcode, four-byte padding, strings, arrays, fixed point and nullability. Process partial/coalesced messages, short writes, EAGAIN/EINTR and disconnects. Receive SCM_RIGHTS separately from bytes, consume fds in signature order and close each exactly once. Bound pending bytes/fds and handle ancillary truncation. |
| Object lifetime and typed dispatch on both sides | 2–4 weeks | Keep client/server ID ranges, generation/lifetime, version, interface and request signatures consistent. Implement registry bind/remove, new_id including dynamic bind, destructors, callback retirement and delete_id reuse. Keep callbacks from observing a recycled object. |
| Reproducible XML generator without crates | 1–3 weeks | A std-only build.rs or checked-in in-house generator reads pinned XML, handles the used XML grammar/escaping, versions, enums, nullable objects, destructor annotations and cross-protocol interfaces. Emit marshal/unmarshal pairs and version checks. Generated files need deterministic regeneration and review on XML updates. |
| Interoperation and verification | 2–5 weeks | Check client and server independently against reference peers, including split reads, multi-fd ordering, disconnect during flush, ID reuse, slow clients and version skew. Maintain fixtures and regression coverage as extensions evolve. |

**CITED / MEASURED calibration.** The pinned reference's wire and socket source files contain 295 and 616 lines including tests/comments, the Rust server implementation directory about 2,050, and the scanner source about 2,587. These exclude the public typed APIs, generated protocols and much client code. The Wayland specification defines fd order in the message stream without requiring an fd to arrive beside a particular message byte. The stable Rust 1.99.1 compiler rejected `std::os::unix::net::SocketAncillary` as unstable. A zero-crate implementation therefore needs its own native `sendmsg/recvmsg` boundary or equivalent OS bindings on this target. [Protocol and wire format](https://wayland.freedesktop.org/docs/book/Protocol.html) · [Reference scanner](https://github.com/Smithay/wayland-rs/tree/05196740da57e41b60a9e9f8e35079e9bd29b89a/wayland-scanner/src) · [Compiler check](raw/ancillary-check.txt)

**What could be saved.** A single-owner slab and indices can replace some Arc clones, locks and per-resource boxes. Borrowed decode views and pooled fd/byte buffers can reduce temporary allocations if their lifetimes end before storage reuse. Preallocating callbacks could target the measured two Rust allocations per sync. For four-scalar requests, Rust had zero measured incremental allocations. A specialized codec could avoid the one intercepted native allocation seen with system libwayland. The **312,152 B** fixed-reply control was 172,032 B smaller than the Rust server and 118,784 B smaller than the system server. Those gaps also buy registry binding, validation, multiplexing and generated protocol dispatch. They are not estimates of the size recoverable from a feature-equivalent replacement. Both approaches retain the Unix IPC handoff, client processing, any compositing pass and the display deadline.

## 4. Rendering and input implications

### Single-thread software copy floor

**MEASURED · 5800X3D, logical CPU 4, performance governor, Linux 7.3.7, rustc 1.99.1, native CPU target · heap memory, no graphics backend.** Std-only release Rust, fat LTO, one codegen unit, panic abort, stripped. Each process preinitializes source and destination, warms each pair twice, then records 320 timed copies per case. Three processes give **960 samples per row**. p99 uses nearest rank. GB/s counts copied payload bytes once. The full XRGB8888 frame is **29,491,200 B**, and the 800×600 rectangle is **1,920,000 B**. Pitched rectangles copy 800 pixels per row from and to surfaces with 5120-pixel stride. The 48-pair rectangle workload touches more pixel data than fits in L3. [Rust benchmark](raw/blit.rs) · [Individual samples](raw/measurements/)

| Operation | pairs | n | min / median / max ms | p99 ms | median GB/s | p50 / p99 of 8.33 ms |
| --- | --- | --- | --- | --- | --- | --- |
| frame | 1 | 960 | 0.469/0.505/1.009 | 0.840 | 58.4 | 6.1% / 10.1% |
| frame | 4 | 960 | 1.337/1.893/4.043 | 2.781 | 15.6 | 22.7% / 33.4% |
| rect-packed | 1 | 960 | 0.034/0.036/0.292 | 0.088 | 52.6 | 0.4% / 1.1% |
| rect-packed | 48 | 960 | 0.040/0.108/0.416 | 0.303 | 17.8 | 1.3% / 3.6% |
| rect-pitched | 1 | 960 | 0.044/0.046/0.238 | 0.099 | 41.4 | 0.6% / 1.2% |
| rect-pitched | 48 | 960 | 0.134/0.285/0.601 | 0.553 | 6.7 | 3.4% / 6.6% |

**INFERRED.** One frame pair uses 56.25 MiB, small enough to benefit from this CPU's 96 MiB L3. Four rotating pairs occupy 225 MiB. A full-size XRGB output buffer adds 28.125 MiB, two add 56.25 MiB, before client buffers. Rendering directly into an available host shm buffer can avoid an intermediate copy in `wm`. Sending its fd, attach, damage and commit passes a reference. A software host may still copy/blend the damaged area into its own output, while a GPU host may upload/import and composite. A host that needs one additional full-frame copy of similar memory would consume another measured copy interval. A 2.78 ms copy alone is a third of the 120 Hz budget. The host can have different caching, stride, WC mappings, GPU traffic and buffering. No mandatory CPU memcpy count follows solely from nesting. Buffer reuse must wait for release. [Wayland content updates](https://wayland.freedesktop.org/docs/book/Content_Updates.html) · [libwayland shm API](https://wayland.freedesktop.org/docs/html/apc.html)

**Direct scanout.** An eligible dmabuf can replace the primary scanout framebuffer without copying all pixels. CPU work still includes eligibility tests, synchronization and submitting the commit. The compositor may retain its fallback renderer, mapped driver libraries and buffers while scanning out a client buffer, so bypassing a render pass need not reduce RSS. If a fractional transform, incompatible modifier or overlay forces fallback, a frame suddenly incurs the composition cost. GLES can offload much of the pixel work but load Mesa and its driver, as the Cage P/G rows illustrate. Pixman limits driver memory but puts damaged-pixel work on CPU. Direct-scanout RSS, CPU, VRR and tear latency lack hardware observations in this study. [DRM atomic KMS and planes](https://docs.kernel.org/gpu/drm-kms.html) · [Mesa EGL driver model](https://docs.mesa3d.org/egl.html)

**INFERRED testability.** A B3 headless backend can use an owned XRGB buffer per virtual output with an injectable monotonic clock. An agent can drive the private seat through the virtual-keyboard protocol, wait for a damage/commit serial, and read a checksum or screenshot from the rendered buffer. A nested backend can additionally compare the host's captured pixels. wl_surface frame callbacks authorize further drawing. Presentation-time feedback reports the compositor's presentation timestamp and flags when supported. A simulated clock must be labeled synthetic, and hardware page-flip timing requires a KMS backend. [Presentation-time protocol](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/main/stable/presentation-time/presentation-time.xml)

### Work owned by the project

- **Nested seat and keymap.** Receive the host's `wl_keyboard.keymap` format, fd and size. Retain an owned fd or duplicate it with `try_clone`, and send that same mapping to inner keyboards. With the identical map, host depressed/latched/locked masks and layout group can be forwarded. Translate focus and serials into the inner seat's namespace, track keys down across enter/leave, deliver repeat info and handle keymap replacement. Generating new serials and forwarding borrowed fds can use safe std and wayland-rs. The xkb_v1 payload is NUL-terminated XKB text. Clients using keyboard v7+ map the fd privately. [Core protocol XML](https://gitlab.freedesktop.org/wayland/wayland/-/blob/main/protocol/wayland.xml)
- **Headless or physical keyboard.** Headless can ship an expanded static map with a trailing NUL in a read-only regular file, open it using std and send its fd and length. Offline `xkbcli compile-keymap --layout us` produced 71,249 B of text here before the protocol terminator. The generated fixture can be packaged without a runtime xkbcommon dependency. [Offline keymap check](raw/keymap-check.txt) In-house input state must match modifier indices in that exact map, including left/right keys, lock toggles and groups. Supporting arbitrary layouts, compose/IME interactions and layout-sensitive shortcuts expands the work. For a fixed headless test seat, the input source can supply deterministic key and modifier events. [XKB state components](https://xkbcommon.org/doc/current/group__state.html)
- **Native input.** Discover and authorize seat devices, track hotplug, handle suspend/resume and revocation, read evdev events, coalesce SYN_REPORT and resynchronize on SYN_DROPPED. Pointer acceleration, touchpad gestures/palm rejection, touch calibration, quirks and multi-device state are application responsibilities without libinput. Plain reads can use safe byte buffers and decoding. Capability/state ioctls and low-level seat/session negotiation need an ABI implementation unless delegated to a system service. [Kernel input event codes](https://www.kernel.org/doc/html/latest/input/event-codes.html) · [libinput scope](https://wayland.freedesktop.org/libinput/doc/latest/what-is-libinput.html)
- **Output and acceleration.** Software KMS needs authorized access to a primary node, connector/CRTC/plane/property enumeration, dumb buffer allocation, kernel-returned pitch, mmap, framebuffer registration, atomic modeset/page flips, completion events and safe reuse. A render node alone cannot program the connector. For accelerated import/scanout, handle formats/modifiers, dmabuf plane fds, strides/offsets and fences. GBM allocates driver-compatible BOs. EGL/GLES supplies context/import/render functions. Calling native libraries without Rust crates requires hand-audited extern declarations, ownership and teardown. Implementing GPU allocation/rendering entirely in-house instead takes on hardware/driver-specific work. Raw ioctl/mmap, pointer-backed slices and external function pointers are unsafe boundaries. A software-only nested/headless renderer can avoid most of them, but shm pool mapping must handle bounds, lifetime, resize/truncation and SIGBUS. [Kernel DRM userspace API](https://docs.kernel.org/gpu/drm-uapi.html) · [KMS dumb buffers](https://docs.kernel.org/gpu/drm-kms.html) · [Mesa EGL](https://docs.mesa3d.org/egl.html) · [Reference shm handling](https://wayland.freedesktop.org/docs/html/apc.html)

## 5. Criteria matrix

**M means measured here, C means cited upstream behavior and I means engineering inference.** Same 5800X3D / RX 7900 XTX, kernel 7.3.7, wayland-rs versions in §2. Reference values correspond to §1's specific backends. The columns compare transport choices for the decided Wayland architecture.

| Criterion | wayland-rs Rust | wayland-rs system | In-house wire |
| --- | --- | --- | --- |
| Latency | M 21.89 µs median sync, 35.72 µs p99. Shares the IPC and display deadlines in §1. | M 22.89 µs median sync, 37.86 µs p99. Tail spread exceeds the median gap. | M 17.88 µs fixed-reply control. I equivalent-semantics latency remains unmeasured. Pixel deadlines still apply. |
| CPU | M zero idle ticks/30 s. Zero incremental Rust allocations in the scalar test. | M zero idle ticks/30 s. One additional intercepted allocator call per scalar request. | I blocking epoll can sleep. Single ownership may reduce locking. Scalar allocation saving unobserved. |
| RAM | M 605 KiB median PSS, 2316 KiB RSS. Per-client transport buffers and resource state grow with load. | M 638 KiB median PSS, 2540 KiB RSS. Native libraries share some physical pages with other processes. | I arenas can cap bookkeeping. Active memory awaits a complete implementation. Each full surface buffer can dwarf the transport floor (28.125 MiB). |
| Disk I/O | M 7 openat calls, 0/0 warm storage bytes at verified ready. | M 15 openat calls, 0/0 warm bytes. | I XML generation can stay at build time. Dynamic loader, socket/keymap, config and cold executable pages remain. |
| Disk footprint | M 484,184 B ELF plus 2.812 MiB mapped libraries. Scanner/build tools outside runtime. | M 430,936 B ELF plus 3.019 MiB mapped libraries. Installed delta depends on preexisting libwayland. | M incomplete fixed reply 312,152 B. I final codec, generators and protocols unmeasured. |
| Safety | C typed dispatch/OwnedFd, transitive unsafe incl. rustix. M local unsafe in the epoll adapter. | C typed facade above native libwayland and libffi. Same epoll ABI boundary. | I application owns alignment, ancillary data, object lifetimes, decoding and OS ABI safety. Bounds and ownership can be safe Rust above narrow syscall wrappers. |
| Testability | M isolated discovery, idle and scalar tests. I a headless output plus controlled seat and frame tap enable pixel tests. | M identical wire probe passes against this backend, useful as an independent transport peer. Same output/seat work remains. | I independent reference peers and XML compatibility tests become essential. The codec itself can be tested using socket pairs and deterministic streams. |
| Full DE over time | C active protocol packages cover both directions and extensions. I policy, rendering, accessibility, input and session lifecycle still belong to `wm`. | C same typed ecosystem plus distribution libwayland updates. I native version/packaging compatibility enters the release matrix. | I highest control over resource limits/dispatch, plus ongoing conformance and dual-role generator maintenance. GTK/Qt/Xwayland integration requirements in §1 apply equally. |

## 6. Threats to validity and reproduction

- **Feature equivalence.** The `wm` stub services discovery and binds. A functioning compositor needs clients, surfaces, focus, damage, releases and output. Comparing its 605 KiB directly to Cage with a terminal would assign the terminal and renderer's savings to the transport. Likewise smallvil's continuous redraw is a demo policy. A complete X server, compositor or DE can exercise paths outside every sample here.
- **Timing and attribution.** Fixed order, warm caches, active host desktop, scheduler and shared PSS denominators affect results. Earlier nested batches overlapped other isolated benchmarks. Some X/Cage samples overlapped short probes or builds. Repeated observations and ranges are given, without confidence intervals. Zero CPU ticks means below 10 ms quantization per interval. Context switches omit worker threads and do not directly count hardware wakeups. A perf self-test worked. Queued per-process perf runs were canceled at the scope change. The retained per-process counters are from procfs.
- **I/O and disk.** `/proc/PID/io` reports physical storage accounting rather than logical reads. Page cache was left intact. Captured logs, Mesa caches and helpers affect writes. Mapped file size excludes fonts, config, shaders on disk, unused optional libraries, build tooling, and GPU memory. Summing per-process library columns double-counts common files. RSS double-counts shared pages. Simultaneous PSS is the better stack comparison. Totals exclude deliberately inert helpers (Cage's lifetime sentinel, terminal child) and the benchmark driver.
- **Typical and worst behavior.** One idle terminal is a minimal steady state. Repeated paint and rotating buffers are explicit stressors, not worst-case bounds. Font fallback occurred in xterm. Terminals, decoration sizes and cache footprints differ. The copy microbenchmark does no alpha blending, clipping, scaling, color conversion, texture upload or scanout. The highest observed time is a finite-sample maximum. No cold boot, memory pressure, multi-monitor/mixed refresh, high client count, input flood or adversarial scheduling test was performed.
- **Physical latency.** Xvfb has no scanout. Headless output timing, readback and extra nesting affect the Wayland distributions. The Rust server sync microbenchmark includes the Python reader and two returned messages. Each synthetic latency figure has a different start/end definition from physical input-to-photon timing. A DRM/seat session, KMS timestamps and an external input/display measurement would be needed for the latter.
- **Reproduction and ownership.** Run commands in a fresh directory under `/tmp`. The full flags, private display setup, release manifests/locks, independent readiness probes and raw trial records accompany this report. The repository root build is independent of every measurement. [Commands and file guide](raw/reproduce.md) · [Raw outputs](raw/) · [Rust toolchain](raw/toolchain.txt)
