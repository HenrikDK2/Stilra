# Development log

Record internal changes with purpose, affected area and verification. Keep recent entries brief; Git retains older history. Follow [documentation maintenance](documentation.md).

## 2026-12-14 — WM reliability

Validated security-context listeners and removed poll registrations on rejection, terminal errors and close. Preserved explicit acquire fences through descriptor failures and planes without fence support. Geometry inset and buffer placement arithmetic saturates after combining offsets. Virtual wheel events include their continuous axis and bounded discrete metadata.

Xwayland transfers unregister before closing descriptors, including expiry and reset; expired requests receive refusals. Native clipboard discovery uses the shared authorized owner and excludes X text from re-export.

Portal private attachment precedes child launch; attachment failures retry without leaving a disconnected companion running.

HDR replacement prepares resources before changing the active session. Registered device/input owners and callback cookie allocation survive replacement; blobs are owned during construction. Old framebuffer, dumb-buffer and cursor owners retire after a successful blocking modeset. Color restoration follows successful signaling writes, including metadata writes before a modeset.

Foreign parent references track every import and multiple children. Reparenting and role reuse detach old ownership; dead exports notify surviving imports once and clear only their current relationships.

DND offers own terminal completion after the input grab ends. Disconnect cancels unfinished modern drops once; explicit legacy completion and acceptance rules remain compatible.

Input holds track hardware, routed devices and authorized virtual sources. IME forwarding and focused pass copies share delivery evidence. Focus changes clear logical keys; abandoned X queues close delivered releases, and overflow drains delivery without clearing source ownership. Reset cancels drags, restores overrides and clears decoder gestures; device removal retires its source before ID reuse. Button scrolling sends its matching release.

Regressions cover these boundaries and [capture privacy](../usage/capture.md#screen-sharing). Native CI passes published WM/component suites, including listener and SHM checks restricted locally. Baselines are unchanged. Logs record Vulkan skips; physical scanout remains unverified.

## 2026-12-14 — WM stress optimization

Earlier rendering, capture, SHM and profiler lifetime work remains in Git history. Local CPU and shader comparisons passed; production Vulkan and hardware measurements remain pending. See [profiling](profiling.md) for benchmark methods and capability limits.
