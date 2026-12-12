# Handoff (single agent, branch `WIP`)

Solo by default: implement, verify, commit. Explicit lead: [lead](lead.md). Keep owner scope; tick in same commit. First unchecked unless dependencies/owner priority override. History: `git log`.

## Integration status
- WIP through `f8bfea45` includes the ten branch checkpoints and embedded viewer. Acceptance boxes cover integration, including [independent acceptance](verification.md#independent-acceptance). Keep WIP until gates pass.
- Rust 1.100.1 without Nix: workspace all-target bench-fast check, fmt, strict Clippy, shader comparison, 141 tooling tests, both configured hook smoke sequences, 173 focused product tests, 4 input wake tests and manual wake benchmark passed. Independent review covered privileged paths, direct transfers and agent hooks. Transfer blockers addressed and re-reviewed.
- [Agent VM](dev-shell.md#agent-verification) runs on WIP pushes. Use its desktop job for process_vm and Vulkan coverage, packages for Nix checks and session for full KVM. Run 48933244100 on 9ff9e59f passed all three, including 61 WM tests (one ignored), 20 viewer runs and full reboot coverage. Check all jobs at the candidate SHA. On restricted Debian agents, scripts/dev/agent-shm also runs the shared-memory regression under QEMU.
- Agent policy update: unit-test scope, 300-line file limit and third-party speed rule unchanged. Independent review of 34e42072 found no hook or settings blockers. All 126 tooling tests passed after restoring the XWayland socket fixture. Paired trials remain.
- Next: finish branch gates, affected journeys with failing-first and assigned 20/20 evidence, [paired context trials](docs-maintenance.md) and independent integration acceptance. Keep owner hardware checks separate.
- Use `scripts/dev/dev`; without Nix use `nix/rust-toolchain.toml`, a writable CARGO_TARGET_DIR and `cargo build --locked -p stilra-dev`. One commit per task, no attribution trailers.

## Gate (per task, before commit)
- `cargo fmt --check`; `cargo clippy -p CRATES --all-targets -- -D warnings`; named task tests. panel/stilra-notifications-daemon: --bins only; panel tests never link wm/stilra_journey (duplicate allocator).
- `$CARGO_TARGET_DIR/debug/stilra-dev`: check-quality, check-lines (300 code lines), check-guards (crate size advisory), check-attribution; UI check-ui-home, docs check-docs/check-budget. Follow [verification](verification.md).

## Tasks
- [ ] 2. xwayland-cursor `a7f55bc8`: KMS, GPU callback and software tests passed. Verify Steam/XWayland shape changes. Contracts: input.cursor, window.xwayland, display.presentation.
- [ ] 1. wm-loop-pass: harness split and size checks passed. Local bench-fast medians 0.428/0.433/2.285/3.480 µs. Historical baseline and prior candidate in `a7f55bc8`, no local paired comparison. Contracts: performance.architecture, performance.resources, performance.measurement.
- [ ] 3. wine-input `10925fe8`: ICCCM focus and key handover tests passed. Run Wine journey. Contracts: window.xwayland, window.activation, input.keybindings.
- [ ] 4. security-f2 `293ed72`: privileged helper tests passed. Verify Nix store resolution and polkit in VM. Contracts: files.permissions, files.trash, session.polkit, coding.issue-review.
- [ ] 5. files-fuse-ops `00cfb5ce`: late writers, recovery records and restrictive modes covered. Multiple links to one source inode stop fallback cleanup before deletion. Verify device undo/redo and conflict UI. Contracts: files.navigation, files.permissions.
- [ ] 6. files-gvfs-monitor `13da988`: fake GIO and isolated runtime discovery passed. Verify phone discovery on hardware. Contracts: files.navigation, files.config.devices.
- [ ] 7. files-kbd-nav `2f011e24`: shared focus rings and keyboard tests. Run journey_keyboard. Contracts: files.navigation, files.selection, files.pointer, design.principles.
- [ ] 8. orch-base-fix: focused tooling and hook checks passed. Complete branch gates and context trials. Contracts: verification.gates, assignment.format.
- [ ] 9. panel-notice-icon `42343b7f`: deferred raster lookup, image priority, fallback bell and row geometry. Check visible transitions at multiple scales. Contracts: surface.notifications, panel.base, app.widgets, design.principles.
- [ ] 10. panel-tray-layout: unified status and tray grid tests passed. Verify overflow and hit areas in session. Contracts: panel.tray, panel.base, design.principles.
- [ ] 11. files-viewer `f8bfea45`: click vs drag, dismissal, reduced motion and aspect/clip regressions passed. Run journey_viewer. Contracts: surface.viewer, rendering.animations, app.widgets, design.principles.

## Then (not started, in order)
- `files-devices-ui` (needs 5, 6, 7): `files/src/app/sidebar/devices*`, `navigation.rs`.
- `x11-tray-proto` (needs 3): `libs/protocol/x11/src/{lib.rs,events*,requests*,wm/atoms.rs}` -> `xembed-tray-bridge` (new `packages/wm/xembed-tray/`) -> `wm-xwayland-tray-isolation` (needs 2; `wm-xwayland` + `wm-session/src/spawn/`).

## Context
- Bug fixes/features only after task 1 (no optimization). Terse reports, disclose unverified gates; merge/push finished gated work to `main`.
- Vulkan-only, lavapipe fallback; Nix-only install; B-HDR native gamut default.
- Open notes: LGN-01 `TakeDevice`/`ReleaseDevice` still sync; WMH-08 inhibitor escape key = owner choice; UD fix `fb8d4be7` not independently re-reviewed; colour management intentionally skips protocol v1 `max_cll`/`max_fall` range error (mpv).
- Hardware pending: [owner acceptance checks](../testing/hardware-test.md#owner-acceptance-checks).
