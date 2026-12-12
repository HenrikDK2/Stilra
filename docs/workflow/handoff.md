# Handoff

## Active tasks

### Security review

Source references use revision `78433a0d`. Severity assumes the conditions in each task. Verify changes in isolated fixtures.

- [ ] **High** Finish verification of keyboard privacy. Per-event IDs run from evdev to compositor delivery. Isolated tests cover synthetic input before/during lock, trace text, a segment snapshot, the profile ZIP and benchmark timing/queue joins. Verify the full authentication journey and on-disk rolling recorder. Older recordings may contain keycodes.
- [ ] **High** Restrict lock recovery to an authorized locker. If the owner dies, any unsandboxed Wayland client can take over and gain unlock authority. Verify the desktop stays hidden, unrelated clients cannot take over and approved replacements still require authentication. See `packages/wm/wm/src/handlers/session/session_lock.rs:97-107,152-164,190-230` and `security_context.rs:29-34` in the same directory.
- [ ] **Medium** Strengthen optional capture and panel allow rules. Executable names can match unrelated unsandboxed programs; saved paths can point to replacements. Verify ambiguous identities need fresh capture consent and cannot inherit panel control. Preserve the default capture prompt. See `packages/wm/wm/src/capture/policy.rs:1-6,219-245`.
- [ ] **Medium** Limit virtual input to approved clients. Ordinary unsandboxed clients can reset idle lock timers and send events to sensitive prompts. Verify unauthorized events cannot change idle time or operate protected UI. Preserve approved accessibility input. See `packages/wm/wm/src/handlers/seat/virtual_keyboard.rs:2-48`, `virtual_pointer.rs:3-50` and `packages/wm/wm/src/session/idle/evaluate.rs:52-68`.
- [ ] **Medium** Authorize the configured input method. If the slot is vacant, any unsandboxed client can register and receive keys for enabled text inputs. Verify unrelated clients cannot take the slot and the approved method receives no lock-screen presses. See `packages/wm/wm/src/handlers/seat/input_method/method.rs:98-123` and `grab.rs:26-35,63-102`.
- [ ] **Medium** Limit clipboard management to approved consumers. Unfocused unsandboxed clients can subscribe to/replace clipboard and primary selections. Verify both data-control protocols enforce approval and ordinary focused paste works. See `packages/wm/wm/src/handlers/selection/data_control.rs:145-188` and `packages/wm/wm/src/handlers/mod.rs:45-59`.
- [ ] **Medium** Sanitize issue report contents. Filename filters miss sensitive values in ordinary config/logs, exposing them to report recipients. Export only approved fields by default. Verify synthetic secrets in allowed filenames stay out of manual, crash and profile ZIPs. See `packages/wm/wm-session/src/report/mod.rs:45-63,150-168` and `logs.rs:104-142`.
- [ ] **Medium** Publish reports from an exclusive private temporary file. Reused partials can overwrite other files or retain broader permissions; writers can collide. Verify existing files and symlink targets stay unchanged and concurrent reports publish separately with mode 0600. See `packages/wm/wm-session/src/report/mod.rs:118-143,177-182`.
- [ ] **Medium** Apply credential process dump protections to the greeter and lock screen. With system crash dumps enabled, their memory can contain live passwords. Verify protection before input and throughout authentication. See `libs/platform/sys/src/secret.rs:137-149`, `packages/lock-screen/lock/src/main.rs:46` and `packages/greeter/stilra-greeter/src/main.rs:210`.
- [ ] **Low** Retire the optional Polkit cookie argument mode. This mode exposes confidential challenge data to process argument readers. Verify cookies travel only through the helper pipe and unsupported helpers fail closed. See `libs/services/polkit/src/helper.rs:43-67`.
- [ ] **Low** Verify the packaged ZIP helper. Files now pins bsdtar at build time in Nix and checks trusted system locations elsewhere. Isolated tests reject PATH, runtime overrides, missing and untrusted helpers. Run the existing AES-256 round-trip test in the Nix dev shell and verify the installed wrapper.
- [ ] **Low** Erase temporary credential copies. Greeter serialization uses ordinary fills; the network agent keeps secrets in ordinary strings, potentially leaving memory residue. Verify sensitive buffers are securely cleared after success, cancellation and errors. See `libs/services/greetd/src/lib.rs:66-71,93-106`, `libs/services/network/src/secret_agent/profile.rs:17,213-245` and `libs/platform/sys/src/secret.rs:6-12`.
- [ ] **Low** Protect network credentials during Secret Service transfers. Plain sessions expose passwords to authorized session-bus monitors. Verify encrypted exchange with supported providers and safe current-use behavior if protected storage is unavailable. See `libs/services/network/src/secret_agent/store/replies.rs:23-32` and `store.rs:173-182`.

### Security review of desktop apps and panel

Static review at `182e90f512ed4f6946365b85b1c6645882222213`. Verify each task with isolated fixtures.


### Completed

- [x] Agent VM audits Cargo.lock against RustSec in the packages suite. An isolated advisory blocks the affected version and passes after an update.

- [x] Tray menus cap text, source icons and scaled raster caches per page and stop at eight pages. Synthetic tests measure retained artwork and labels and walk Back to the root.

- [x] MPRIS caps retained snapshots, artist counts and UTF-8 labels and drops oversized IDs and URLs. Private bus tests cover aggregate bytes, repeated updates, turnover, titles, transport and seek targeting.

- [x] Hidden toast editors cancel the draft and clear the control focus. Isolated input tests cover collapse, exit animation, clipping, reopening, visibility and recipient checks. Graphical journeys remain unrun.

- [x] Toast and history skip action pairs with unsupported keys. Isolated protocol tests reject two colliding overlong keys and preserve an exact 128-byte Unicode key in both ActionInvoked paths.

- [x] Icons enforce the 4 MiB read cap on the opened regular file. Private tests reject special and oversized artwork, bound a growing read to one excess byte and resolve a linked theme icon.

- [x] Desktop catalogs skip special files and entries over 1 MiB. Isolated discovery skips both and resolves a linked launcher.

- [x] Files and Image Viewer share a 256 MiB encoded-file limit. Isolated tests cover a FIFO, oversized sparse file, a valid image symlink on the same worker and exact stopping after one excess byte on growth.

- [x] Video probes and decoders read the same checked descriptor. An isolated path swap proves both helpers see the original, Files discards the frame and the old cache key stays empty.

- [x] Files opens shared video thumbnails and decoder output as nonblocking regular files. Isolated FIFO tests cover both reads and confirm the worker can still produce a valid frame.

- [x] Files carries the selected archive stamp through queued jobs and confirms it before extraction. Private tests reject replacement before launch and verify both that helpers read the original after a rename and that Trash preserves the replacement.

- [x] Files caps archive listings at 100,000 members and 16 MiB of names. Isolated helpers stop before completing oversized listings and the same runner accepts a valid listing afterward.

- [x] RAR extraction rechecks consent after either listing or extraction fails. Four private helper cases cover cancellation and approval for both fallback routes, with failed staging removed before prompting.

- [x] Direct capture honors `remember=never` for new and existing saved grants. The isolated compositor policy test covers startup/reload configuration, explicit app rules and reenabling saved grants.

- [x] Restore idle windows after GPU loss when a released SHM buffer was destroyed. Recovery checks the saved row hashes before displaying the pixels. Changed data or missing hashes on a destroyed buffer still require a client repaint. The device-loss and hidden-commit journeys and WM library tests passed under QEMU with lavapipe. The full WM suite remains unverified.
