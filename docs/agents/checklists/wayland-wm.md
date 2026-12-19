# Wayland and WM

Compositor, session, and display invariants. Every item needs a test that fails if the guard is removed.

- **Surface & client lifecycle.** Destroying a surface, subsurface, popup, or client mid-commit or mid-grab leaves no dangling focus, grab, or render-list entry. *Test:* drop client/surface during active grab or animation -> compositor stays clean.
- **Output hotplug & scale.** Adding, removing, disabling, or changing scale/mode/VRR on an output never strands windows, panics on zero size, or corrupts damage rects. *Test:* hotplug/remove primary output with open windows and popups.
- **Session lock & DPMS.** Locked state never leaks behind-lock surfaces, pointer/keyboard focus, screenshots, or screencasts; lock client crash keeps session locked ([session-lock contract](../../contracts/session-lock.md)). *Test:* kill lock client -> fallback lock stays opaque and blocks input.
- **Atomic commits & fences.** Missing, late, or failed buffer/fence/DRM commits do not wedge the render loop or stall other outputs. *Test:* inject late fence or refused SHM -> compositor recovers without hang.
- **IPC & D-Bus ordering.** Reordered, duplicate, or disconnected IPC/D-Bus calls never leave partial state or zombie requests. *Test:* disconnect peer mid-request -> state rolls back cleanly.

**Siblings:** list every related protocol object, surface role, or output path checked.
