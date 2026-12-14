# Development log

Record internal changes with purpose, affected area and verification. Keep recent entries brief; Git retains older history. Follow [documentation maintenance](documentation.md).

## 2026-12-14 — Developer launchers

Improved startup and cache correctness across wrappers, worktrees, environments, sandboxes and sessions. Tests and measurements: [launcher preparation](launchers.md).

## 2026-12-14 — WM reliability

Security-context listeners validate socket roles and retire failed registrations. Acquire fences survive errors and unsupported planes. Geometry saturates combined offsets; virtual scrolling supplies continuous and bounded discrete events.

Xwayland transfers unregister on completion, failure, expiry and reset; expiry sends refusals. Restored clipboard text uses authorized native ownership without X-text feedback. Portal attachment precedes child launch and retries cleanly.

Staged HDR replacement preserves device/input owners and callback cookies; construction owns blobs. Scanout and cursor resources retire after a successful blocking modeset. Color restoration follows committed signaling, including earlier metadata writes. Failed VRR restoration retains its obligation while color restoration still runs.

Foreign parenting survives multiple children, reparenting, role reuse and teardown. DND offers retain completion after grabs end; destination loss cancels unfinished modern drops once, preserving legacy rules.

Input holds retain hardware, routed and virtual sources; IME forwarding and pass copies share delivery evidence. Focus changes clear logical keys; abandoned X queues close matched releases without erasing source holds. Reset retires drags, overrides and gestures; unplug retires sources before ID reuse. Button scrolling closes its press. Key-caused modifiers follow delivery, queued keys retain historical masks, and standalone updates remain immediate.

Idle notifications start their minimum timeout at creation. Deadline addition saturates; lifecycle cleanup retires dead observers. Centralized transitions honor [inhibitor creation timing](../usage/session.md#idle-and-power) and preserve notification alternation.

Copier selection and advertised capabilities refresh together; old-copy errors identify their device. Renderer changes retry eligible current GPU buffers while preserving newer queued content and atomic subsurface updates. Failed renderer submissions discard submitted presentation feedback while preserving callbacks for subsequent pacing.

Regressions cover these owners and [capture privacy](../usage/capture.md#screen-sharing). Native CI passes published WM/component suites, including operations restricted locally. Baselines are unchanged; logs record Vulkan skips and physical scanout remains unverified. Earlier optimization evidence remains in [profiling](profiling.md) and Git.
