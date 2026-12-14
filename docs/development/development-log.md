# Development log

Record purpose, area and verification. Follow [documentation maintenance](documentation.md); Git retains history.

## 2026-12-14 — WM work suppression

Blur propagation suppresses repeated derived full-tile invalidations in first-event order; partial regions retain their traversal. Regression fixtures compare warmed cache and damage metadata with the previous traversal, including cover, geometry transitions and distinct halo paths.
History invalidation tracks changed stack prefixes, alpha, blur regions and visible outline shape.

Callback queries use sorted membership and count waiters once. Occlusion keys track effective geometry, opacity and paint order. Submission, clocks and capture preserve display-owned prefixes and retain later requests while hidden.

Optimized CPU fixtures compare overlap, unique-damage, waiter and submission costs. They do not measure display latency or physical GPU performance. Native Vulkan/session verification and capture review remain separate acceptance requirements.

## 2026-12-14 — DE reliability audit

Copy, archive and cleanup workflows verify inputs, preserve recovery, bound space and cancel helpers reliably. Moves retain removable-media sync. Keyring, clipboard, icon, thumbnail and UI fixes preserve ownership, progress and lint limits. Focused regressions passed; full desktop and hardware validation remain separate.

## 2026-12-14 — Developer launchers

Improved startup and cache correctness; [preparation and verification](launchers.md).

## 2026-12-14 — WM reliability

WM fixes cover listeners, fences, geometry, scrolling, Xwayland transfers, clipboard ownership and portal launch ordering.

HDR staging preserves ownership. Display resources retire after successful modesets. Color restoration follows committed signaling; failed VRR restoration retains its obligation. Foreign parenting survives teardown. DND completion survives grab release; destination loss cancels unfinished modern drops once.

Input routing tracks independent holds and delivery evidence. Focus clears logical keys; reset cancels drags/gestures, and unplug retires sources before ID reuse.

Pointer constraints retire on lost focus or unusable geometry; confinement uses wide coordinate arithmetic.

Idle transitions preserve [inhibitor timing](../usage/session.md#idle-and-power). Renderer retries preserve newer content and atomic subsurface updates. Failed submissions discard presentation feedback, preserving pacing callbacks. Failed replacement completion uses source restoration. Shortcut revocation owns delayed replies and preserves later approvals.

Earlier native CI passed WM/component suites; regressions cover [capture privacy](../usage/capture.md#screen-sharing). Baselines remain unchanged; logs record Vulkan skips and physical scanout remains unverified.
