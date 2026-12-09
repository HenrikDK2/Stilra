# Lead handoff

Read first after any context loss. Update, commit and push after every dispatch, merge, owner request or worker state change. Cap 80 lines.

## Base
- Branch `main` (owner 2026-12-09: lead works on main). Owner test build `443f6ae`; owner profiles from `ca61169`.
- Env `env_01Mc9VDChWoNJ7eEaiaW78jt` (setup script: Nix prep only; workers compile only what their gates need).
- Merges before 06:00 2026-12-09: git log; older handoff text in git history of this file.

## Owner requests (open)
- OWNER 08:5x (crash zip 085053, commit 6dba681): profile key crash = KMS software fallback (banner) painting WP5F textured-only surfaces → 9d0bb5b; notify-send missing on NixOS → wm wrapper PATH; HDR double cursor (white arrow plane + themed pass) = modeset re-attaches arrow plane → lead fix; gates m12. Wallpaper fill colour: ~/.config/stilra/config.managed gone since 08:49 (HM no longer links it) → owner to check HM programs.stilra. Owner: "don't spawn agents, fix it yourself".
- OWNER 09:2x HDR plan APPROVED `.agents/plan-hdr-auto-2026-12-09.md`: always-on HDR, automatic, all monitors (owner: G9 C49G95T edge-lit LCD); owner rulings: always on (not on-demand), any automatic source so the user never thinks, DDC read-only + udev uaccess rule, per-monitor state dir, one `stilra hdr compare` run by owner after first test build, gate G if monitor black floor differs, `hdr match` removed. Order: H0a,H0b,H1,H2 -> H3; H4->H5->H6 after H0a; H7/H8 after owner compare; H9-H11 after H1. Max 3 HDR workers.
- OWNER 09:2x Files bookmarks DnD like panel dock pinning: dragged folder opens an animated gap between bookmarks; works into empty list, at bottom, in between; replaces the failing 5c5d392 pin (journey files-ops pin_by_drag) -> worker BD. Idle budget (wm ~0.1 % CPU, <80 MB) -> idle plan.
- OWNER 05:3x UI rule (design-language): interaction states always transition; tooltips dashboard-styled, only when informative. PU merged; FK parts 1+2 merged, leftovers running.
- VPN icon neutral (owner 06:2x) → lead commit. Files footer device label truncated with room (owner 06:3x) → lead commit (full width unless footer too narrow; owner to confirm). XWayland cursor shape on hover (owner 06:2x) → XC merged.
- Owner checks: .exe icon (FI), panel hover symmetry 1.15 (PU), Files scroll rows + audio card wheel (SC2), outline after workspace switch (O4 merged), X11 button hover cursor (XC merged; theme-named cursors unverified).
- Phase 1 perf before/after numbers in final report; final validation and reprofile.
- Provenance tags banned in docs; check-docs enforces.

## Decisions
- Workers are cloud sessions (create_session, full SHA, outcome branch), never subagents.
- Worker model = exact latest ID: latest Sonnet for most jobs; latest Opus only for tasks too hard for Sonnet, sparingly (owner 2026-12-09, lead.md#dispatch; replaces "perf = Opus": wave 1 keeps running on Opus, later idle-plan items are judged one by one); effort medium; `permission_mode: auto`; tag stilra-perf.
- Non-overlapping phases may run concurrently; wait when paths overlap.
- Agents compile only what their session needs; no environment prebuild (owner, 22:50).
- Tray: two columns when tray items + status indicators exceed five (owner).
- Plan requests: plan mode, two passes, wait for owner confirmation (lead.md#owner).
- Owner reads only the lead; workers silent (worker.md). Lead also silent unless reporting (owner 05:2x).
- Subagents never run on the lead model: `model: sonnet`.
- B-HDR: SDR content in HDR looks exactly as in SDR mode; only HDR-tagged content differs; native gamut default.
- Tests: journey flows for behavior; unit tests only for what interactions cannot reach; visuals via shots.
- Security reviews: lead reviews itself unless owner allows a reviewer. Degraded worker → archive + fresh brief.
- Dropdown list matches its trigger size (owner rule).
- One worker, one deliverable (owner 06:5x; lead.md#dispatch).
- Lead gating: `echo $BASHPID > .target/lead/gating` lets the turn end while gates run.

- OWNER 09:0x direct fixes (no new agents): indicator hold 1.6 s + eased 2.5x fade + taller handle + no inactive outline with handle (6f858b3); sound tooltip live refresh + clock centred in tile (3989c10); audio list wheel scrolls window, fixed overflow height; gates m14 ok.
- OWNER 09:1x direct fixes: Files folder menu drops Bookmark, editor next to terminal, no Compress on single archive, AppImage icons via squashfs scan (5798159); ffmpegthumbnailer in Files runtime (7d2ed2f); DnD folder onto Bookmarks edge pins + Properties Details keeps height (5c5d392). Owner said merge now, fix later: lint + journeys files-ops/files (properties) NOT rerun after 5c5d392. HDR-off crash zip 091712 = old 6dba681 sample.rs panic, fixed 9d0bb5b; owner to rebuild.

## Idle plan (owner-approved 2026-12-09)
- Plan `.agents/plan-idle-2026-12-09.md`; evidence `.agents/profiles/owner-20261209T082421/` (wm 5c5d392, HDR on, apps open).
- Workers latest Opus, medium; brief = YAML + plan section. Owner approved: HDR pointer on cursor plane (in-pass fallback + A/B switch), banners on GPU, no callback throttling (S2 target 0.5 %), 3 workers at once (4 in wave 1).
- Wave 1 (concurrent): I0a bench + owner-idle script, I0b profiler evidence, C5 hotplug, C7 notify spin.
- Chain A: C6 -> C2a -> C2b -> C4a -> M1. Chain B: C3 -> C1a -> C1b -> M3 -> M2. Chain C: C4b. Chains start after I0a scenarios exist.
- Final: owner `owner-idle` S1-S4 + `record --perf 30`; then C8 frame floor, M6 baseline.
H1 MERGED bd0e4c8 (7 plan tests failing at base; unverified HW: TEST_ONLY reject, reload modeset/rollback, restore after toggles; open: reload retries HDR after refusal, hdr_white.rs own defaults; auto HDR now requires EDID BT2020RGB bit: check owner G9 in his hdr report; journeys hdr-*/reload pass; lint was red after merge (3 line limits, quality, 5 clippy errors incl. stale ones in stilra-ui/wm-calibrate that earlier lint runs did not report) -> fixed by H1 follow-up 9db1a15 + lead; lint green 11:5xZ; wm tests + journeys rerunning; archived). H0c `session_018eWcZ8xRqPc82EB1LfWX32` `worker/h0c-compare-metadata` (Sonnet, 11:29Z, base bd0e4c8) then owner test build. H9-H11 unblocked, wait for HDR slot (H4, H3, H0c hold 3). H0b MERGED (test card + `stilra hdr compare`; HDR journey cases now in scripts/journey/hdr_registry.py; checks: lint ok after check-journey learned `**REGISTRY` spreads; hdr-card, calibrate, hdr-identity/parity/sdr-match/cursor/switch pass both renderers; archived). wlclient: 1921 px buffer at 1.15. C7 checks pass. H2 MERGED eddba8f (hdr-identity max diff 72/38 -> 1; open: no roll-off knee above peak, vulkan translucent pointer blends in light = C2a, KMS veil/sprite unverified HW; checks lint + hdr journeys running 10:5xZ; archived) -> H3 `session_018eWcZArRUoxyx3aKr7A1LX` `worker/h3-hdr-dither` (Sonnet, 11:03Z, base d505914). H4 MERGED 211cdd2 (lead security review ok: one fixed read request, checked replies, udev uaccess on display I2C adapters by name glob = seat user can also write DDC with other tools, same as ddcutil; HW unverified: DDC replies, udev rule; open: MaxFALL ignores state white -> H5; checks running 12:1xZ; archived). H5 `session_018eWcZA4oqYdxeoGiFJK8Ah` `worker/h5-luminance-model` (Sonnet, 12:09Z, base 211cdd2). H0a MERGED (squash of 906fe40; checks lint + hdr-sdr-match, profile-session, hdr-switch running 10:3xZ; archived) -> H4 unblocked, dispatch when an HDR slot frees (H0b/H2/H1 hold 3). XR/FA checks passed (lint, xwayland-cursor, files-appimage-icons, files-viewer). HDR wave + BD dispatched 09:21Z at base ec3a594: BD `session_018eWcZATPPLwu9yjzKVgnjz` `worker/bd-bookmarks-dnd` (Sonnet; animated drop only, pin cases pass vulkan, ETA ~12:30Z). FD `session_018eWcZ6gqQpJWquDa9Tey8k` `worker/fd-files-drag-off` (Sonnet, 11:26Z, base 8037135: drag-off regression split from BD).
H3 MERGED 4d8a1cb (blue-noise dither GPU+CPU 10-bit, journey hdr-dither; GPU 8-bpc variant missing, CPU Depth::Eight unwired: no link-bpc signal; ICC/HDR-content rows undithered; HW banding unverified; checks running 12:33Z; archived). H9 MERGED 98233d5 (11 EDID-shape plan tests, snapshot 'max bpc'; YCC-only TVs stay SDR without hdr=yes; infoframe primaries fixed BT.2020; H5 must update white asserts; checks running 12:43Z; archived). H10 MERGED 3304f1a (journey hdr-content only, base already correct; owner-unverified: mpv gpu-next, Chromium HDR video, gamescope; archived). H0c MERGED 6b9806c (`stilra hdr metadata content|none|capped`, compare cycles 6 variants; worker gate --changed never finished; lead checks lint + wm tests + all hdr-* running 12:58Z; HW unverified: infoframe-only commit, none/capped may blank; archived). H11 MERGED 9f1ae4a (docs contract, options.nix +13 output keys, `hdr match` removed; H5/H6/H7 behaviour not documented yet: update docs when they merge; nix flake check not run; archived). HDR next: H6 after H5; owner test build = main after H0c checks pass, then ask owner for one `stilra hdr compare` + profile zip. C4b DROPPED 13:06Z (worker/c4b-loop-batch 3bc3630 unmerged: no scenario wins, base already drains ready fds via epoll(0); motion-1000hz cpu limit fails at base 4.47/4.20 vs 3.37/3.27: open, needs own item; archived). Note: `gate --changed` does not finish in sandbox, workers told to run targeted gates; vulkan hdr-parity load flake once at 10 parallel journeys. C3 MERGED 0c7d914 (callback-only commit fast path + occlusion cache, verify mode in journeys; 1.14->0.97 % core, 0.3 target unmet: rest loop/kernel; State::new now state/init.rs; residual: manager-object requests staging surface state need explicit pending::mark; checks running 13:12Z; archived). C1a dispatched 13:12Z `session_018eWcZ9oQtDtq6gY15itxvc` `worker/c1a-shm-texture-only` (Opus); BD shots reviewed: reorder-mid overlap sent back, rest ok (owner approval pending after fix); FD: 5c5d392 not cause, suspect 5798159.

## Workers
Wave 1 dispatched 08:46Z at base 2d4b703 (latest Opus, medium, auto):
- I0a MERGED e431313 (`just bench-idle`, limits idle_limits.json per build profile, scripts/bench/owner-idle smoke-tested only; dmabuf scenario skipped: no udmabuf; E1,E3,E6,E9 reproduce, E4,E10 partly, E2,E5,E7,E8 not; lint + bench smoke running 11:1xZ). Chains dispatched 11:14Z base e431313: A C6 `session_018eWcZ6HtnF2h4YFjwUnPNg` `worker/c6-banner-gpu` (Sonnet); B C3 `session_018eWcZ77NXqWUAgCGkCCfuy` `worker/c3-callback-commit` (Opus); C C4b `session_018eWcZAhbQU731FAF8sf2UV` `worker/c4b-loop-batch` (Sonnet).
- I0b MERGED 9f (squash of ec4aef1): profiler banners removed, notifications only; lint + profile-gpu/idle/key pass at merge; archived.
- C5 MERGED 94cb62a, archived (gate: lint+tests ok; journey failures load/base only: osd-power, terminal, hdr-sdr-match, wallpaper-default).
- C7 MERGED (timer wakes/toast 21->1, bar per frame, damage = bar; ~1 % core while counting accepted by lead; checks lint + notifications, notification-timer, notification-expiry, profile-idle running 11:0xZ; archived). Profiler follow-ups: no surface->client tag in commit-copy trace; `stilra-profile stop` toast lands in next capture; set(0) disarm counted as zero-delay arm. H2 checks: lint + hdr-identity/parity/sdr-match/switch/cursor pass; lock base failure; polkit-teardown flake hit hdr-cursor once.
- OWNER 10:5x: X11 GL apps print "MESA-EGL DRI3 error: Could not get DRI3 device" -> XD MERGED (glamor/DRI3 when a render node exists; `output { xwayland-acceleration auto|off }`; shm retry once on glamor start failure; path logged; cloud has no render node: DRI3, 10-bit formats, EGL vendor path unverified on HW; owner to test an X11 GL app; checks running 12:0xZ; archived). OWNER 11:0x photo: Super+drag of a floating window leaves orange focus-border lines at old positions (stale damage; real HW KMS/Vulkan/HDR) -> WD `session_018eWcZ8e8kECSuWMyYqUvUE` `worker/wd-move-border-trails` (Sonnet, base d505914). Owner 11:1x: every window; his build = main just before this session; whether older builds had it is unknown. WD no repro in cloud at 7dbeb1f. OWNER 11:2x photo 2: left half of old arrow cursor stays next to the I-beam (HDR, text field) on the pre-session build -> sent to WD. OWNER 11:3x: photos were NOT from latest main (old build, SHA unknown); owner to retest trails + cursor on latest. WD MERGED (journey window-move-trails + WM_TEST_IMAGE_AUDIT only, no repro, no product fix; session idle, resume for option (1) = env-gated per-flip dump of all swapchain/dumb buffers + damage rects if owner still sees it on latest; design in worker/wd-move-border-trails last commit body). Coverage gap: no cloud harness runs paint_dumb/Buffer::paint/GpuTargets with real flips.
Sonnet, base 3f14022 (owner 09:4x bugs):
- XR MERGED 5bfe438 (themed X root cursor). FA MERGED 3582f20 (lead reviewed archive-tool runner: read-only fd, capped output, 20 s kill; real Bloodborne AppImage unverified; type 1 ISO unsupported). Checks: lint + xwayland-cursor, files-appimage-icons, files-viewer running 10:25Z (.target/logs/lead-*.log). Sessions archived.
- GS MERGED 02a8aa8 (lead security review ok; unverified real Discord; recorder takes no modifiers, no Mouse4/5 aliases). FG MERGED 72f83e9 (owner approved white text; follow-up: multi-selected unfocused tiles keep dark 2-line label; no long/wide/RTL name tests). Checks at merge: lint ok; files-trash, files-viewer pass; portal vulkan pass, software failed once at the known portal_button cancellation flake then passed 3/3. Sessions archived.
- FV MERGED 73c6b0c (film frame grid + list bands; shots dir dropped; archived). Lint failed after H0a+FA (desktop.py 301 lines) -> fixed 71fb2c7; lint + hdr-sdr-match, profile-session, hdr-switch, files-viewer pass both renderers (H0a + FV verified).
Lead direct (owner 09:4x, crash zip 093739): HDR-match crash = modeset CPU frame without materialize (3f14022); HDR double pointer = scanout planning attached the cursor plane in software-cursor frames, tray name-only tooltips removed (2351b78, pushed before its gate finished: check .target/lead/gate.log).

## Merged before 10:00
- All earlier workers merged and archived (FK2/FK3, WR, VK2, WP6, PF6-PF16, WP5/WP5F, HC, MI, XC, O4, WJ ...); details in git history of this file.

## Open review notes
- F2 remove_elevated parent-component swap race (low); verified_tool accepts root-owned sticky dirs.
- LGN-01 partial: TakeDevice/ReleaseDevice still sync. WMH-08 inhibitor escape key = owner choice.
- Unverified on real HW: H1 A/B, K1 RTKit/SIGXCPU, R1-R3, WP1 KMS timing, H2 modeset, HC numbers, MaxFALL acceptance.
- WP5 follow-ups after reprofile: SHM ingest off main thread, blur p99 cause.

## Known failures
- webrtc-share software: portal_feedback portal_button cancellation check flakes (3/4 runs per WR); ease settle vs harness unverified. panel-dashboard vulkan scroll-never-settled once.
- panel-dashboard flaky after WJ (portal start timeout once; vulkan Calendar reveal frame once; software passes). launcher software flake once, rerun ok.
- panel-dock gap frames, windows x11_activation, files-ops, launcher software: load flakes → WJ.
- terminal, lock journeys fail at base in cloud env.
- Attribution: never add attribution trailers; hook installed.

## Next actions
0. Gate 2351b78 failed under load; rerun alone: windows, panel-dashboard, files-compress, files-scroll, webrtc-share pass (load flakes); files-viewer fixed 04a81cf (journey expected idle field colour, open dropdown is tinted since FK2); files-ops + files-picker drag-off/pin failures (5c5d392) -> BD; terminal, lock fail at base; polkit timeout not rerun.
1. Watchdog every 10 min; review/squash-merge wave 1; then dispatch chains A/B/C.
2. Owner pending: confirm HDR double pointer + HDR-match crash fixes (2351b78, 3f14022); HM `programs.stilra` config.managed link; later one `stilra hdr compare` run.
