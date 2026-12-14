# Case notes — part 2

[Case-name mapping](journey.md#case-notes) · [Session/panel coverage](journey-case-notes-1.md)

| Area/group | Coverage |
| --- | --- |
| `webrtc-share` | Resize renegotiation/resumed PipeWire frames; fractional-scale 12-window picker: filter, keyboard focus/scroll, source/region select/cancel. Monitor damage, cursor metadata/pixels, Stop across a clock tick, long-name tips, saved grants/revoke. |
| `portal` | Output-power global for normal peers, withheld from sandboxed peers. |
| `lock` | Fingerprint match also requires PAM account success; masked text at fractional scale/after Vulkan loss; logout closes Files, summary omits old warning. |
| `dmabuf-rgba` | Chromium AB24 system/GPU buffers on wide/fullscreen/windowed fractional outputs; compare SDR/HDR SHM colors/cadence/upload/import/readback. In-place Vulkan sampling, software/HDR copy fallback; lavapipe SHM without readback. |
| `logs` | Sandbox rejects host log directories inside writable build mounts. |
| `launcher` | Stock/custom bindings, legacy Look config, optional external Look/Fuzzel; quarter-height placement across scales/sizes; hidden-file exclusion, Steam/XDG folders, parent-path ranking/usage, typo correction, icons/thumbnails, MIME open, keyboard/pointer editing, arithmetic copy and focus restoration; ext/KDE blur compatibility. |
| `files-trash` | Properties/sidebar/marquee/drag/empty-Trash frames; `details-rest`, `details-header-hover`, `details-sidebar-drag`, `grid` tour across scales. Non-1.15 variants omit scale-specific assertions. |

## Windows

| Area | Coverage |
| --- | --- |
| Evidence/overview | Ring overwrite retains dispatch evidence without residency growth; minimized tile under a still pointer; workspace drag keeps offset; overview previews/cycle/cancel/select; full-desktop fractional-scale blur. |
| Timing | Hardware Vulkan drag at 5120×1440, scale 1.15; separate damage, composition, fake flips and scheduler starvation. 95% cadence target excludes only observed starvation; `WM_TEST_KMS_DRAG_STALL_MS=20` is the failing control. Callback-only/independent DMA-BUF redraw at the same refresh; stage records after logout. |
| Layout/focus | Full outlines/accent reload, layout cycling, no stray pixels, animated blur versus settled geometry, focus/stacking/Alt+Tab, close during motion; fractional gaps/Shift-drop previews, drag/nudge, wide centered versus standard master-stack/explicit override. |
| Placement | Reverse tile-reservation order, missing/late apps, silent map, native reclaim, XWayland slot, lift/reclaim, normal layout after close. Silent X11 activation sets urgency without stealing workspace/focus. |

## Calendar and Dashboard

Frosted NetworkManager VPN secrets, Calendar and notifications suppress the striped backdrop on both renderers at scale 1.15. Calendar covers clock gap/corners, month/day navigation, ISO weeks, focus restoration and Dashboard handoff/reversal.
