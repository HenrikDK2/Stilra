# Development log

Record purpose, area and verification. Follow [documentation maintenance](documentation.md); Git retains history.

## 2026-12-14 — Overlay initialization

Source review confirms menu extraction preserves initialization, background, wake descriptors, clipboard eligibility and event handling.

## 2026-12-14 — Developer launchers

Improved startup and cache correctness; [preparation and verification](launchers.md).

## 2026-12-14 — WM reliability

Security-context listeners validate socket roles and retire failed registrations. Acquire fences survive errors; geometry and virtual scrolling use bounded arithmetic.

Xwayland transfers unregister on terminal paths. Restored clipboard text uses authorized native ownership without feedback. Portal attachment precedes child launch.

Staged HDR replacement preserves device/input owners and callback cookies; construction owns blobs. Scanout and cursor resources retire after a successful blocking modeset. Color restoration follows committed signaling, including earlier metadata writes. Failed VRR restoration retains its obligation while color restoration still runs.

Foreign parenting survives multiple children, reparenting, role reuse and teardown. DND offers retain completion after grabs end; destination loss cancels unfinished modern drops once, preserving legacy rules.

Input holds retain hardware, routed and virtual sources; IME forwarding and pass copies share delivery evidence. Focus changes clear logical keys; abandoned X queues close matched releases without erasing source holds. Reset retires drags, overrides and gestures; unplug retires sources before ID reuse. Button scrolling closes its press. Key-caused modifiers follow delivery, queued keys retain historical masks, and standalone updates remain immediate.

Pointer constraints retire on lost focus or unusable geometry; confinement uses wide coordinate arithmetic.

Idle notifications start their minimum timeout at creation. Deadline addition saturates; lifecycle cleanup retires dead observers. Centralized transitions honor [inhibitor creation timing](../usage/session.md#idle-and-power) and preserve notification alternation.

Copier selection and advertised capabilities refresh together; old-copy errors identify their device. Renderer changes retry eligible current GPU buffers while preserving newer queued content and atomic subsurface updates. Failed renderer submissions discard submitted presentation feedback while preserving callbacks for subsequent pacing.

Failed replacement completion reuses lost-pixel restoration instead of readback. Pending shortcut revocation owns delayed compositor replies and preserves later approvals.

Regressions cover these owners and [capture privacy](../usage/capture.md#screen-sharing). Native CI passes published WM/component suites, including operations restricted locally. Baselines are unchanged; logs record Vulkan skips and physical scanout remains unverified. Earlier optimization evidence remains in [profiling](profiling.md) and Git.
