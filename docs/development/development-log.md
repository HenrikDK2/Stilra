# Development log

Record internal changes and verification; Git retains older history. Follow [documentation maintenance](documentation.md).

## 2026-12-14 — DE reliability audit

Copy walkers verify opened inputs and strip special modes. Cleanup verifies claimed entries and retains failed recovery; moves preserve removable-media sync. Archive space-budget aborts permit retry; job cancellation stays final, progresses with output and force-cancels bound helpers at shutdown.

Keyring callbacks retain exchanges; drained buses disarm writes. Clipboard transfers are cancellable and retry interrupted writes. Icon searches preserve progress; linked theme and thumbnail indexes use bounded regular reads. Aligned drawing, UI state and test helpers with lint limits; corrected Seek and Task Manager fixtures. Extracted shared editor selection to preserve line limits. SMB formatting follows rustfmt. Focused regressions pass; full desktop and hardware validation remain separate.

## 2026-12-14 — WM reliability

Security-context listeners validate socket roles and retire failed registrations. Acquire fences survive descriptor failures and unsupported planes. Geometry combines offsets before saturation; scrolling supplies bounded axis metadata.

Xwayland transfers retire on terminal events and refuse expired requests. Clipboard restoration retains authorized native ownership. Portal attachment precedes child launch so failures remain retryable.

HDR preparation precedes session changes. Device/input owners and callback cookies retain ownership; blobs remain owned during construction. Display resources retire after successful blocking modesets. Color restoration follows successful signaling writes. Failed VRR restoration retains its obligation while color restoration continues.

Foreign parenting preserves imports and children through reparenting and teardown. DND completion survives grab release; destination loss cancels unfinished modern drops once, preserving legacy rules.

Input sources retain independent holds. IME and focus copies share delivery evidence. Focus changes clear logical keys; queue cleanup preserves matched releases and source holds. Reset cancels drags/gestures; unplug retires sources before ID reuse. Modifier publication follows delivery, retaining queued historical masks.

Idle transitions preserve [inhibitor timing](../usage/session.md#idle-and-power) and notification alternation; deadlines saturate and dead observers retire. Copier capabilities refresh with selection; renderer retries preserve newer content and atomic subsurface updates. Failed renderer submissions discard presentation feedback while preserving pacing callbacks.

Native CI passes WM/component suites; regressions cover [capture privacy](../usage/capture.md#screen-sharing). Baselines remain unchanged; logs record Vulkan skips and physical scanout remains unverified.
