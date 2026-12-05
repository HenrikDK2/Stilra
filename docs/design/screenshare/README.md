# Screen sharing mockups

Current behavior and settings are in [Phase 1](../../phase1.md#screen-sharing). Mockups include planned UI.

Mockup: `mockup.html?state=<s>&theme=dark|light`. Renders:

| State | File | Shows |
| --- | --- | --- |
| `windows` | `windows.png`, `light-windows.png` | picker, Windows tab: card 1 selected, card 2 hovered, card 3 keyboard focus, hidden card, "App asking" card |
| `many` | `many.png` | 12 windows, scrolled: top scroll shadow, cards 10+ unbadged |
| `empty` | `empty.png` | filter with no match |
| `screens` | `screens.png` | Screens tab, Ultrawide center chosen (single selection), HDR tooltip on Color |
| `multi` | `multi.png` | three displays, Identify running (numeral on DP-1) |
| `region` | `region.png` | region drag: scrim outside, snap moment, loupe beside pointer, pin tooltip |
| `region-small` | `region-small.png` | region under minimum, Share disabled |
| `region-cross` | `region-cross.png` | drag clamped at the output edge (multi-output layout) |
| `sharing` | `sharing.png` | LIVE chip open, Sharing popover, focus + capture rings, hidden notification |
| `closed` | `closed.png` | shared window closed, placeholder, Switch source |
| `privacy` | `privacy.png` | Saved permissions, Revoke on hover, undo snackbar |
| `restored` | `restored.png` | remembered grant: toast with live thumbnail, no banner |
| `consent` | `consent.png` | direct capture client asks; Deny focused |

Visual tokens, radii, type, focus ring, glass: `../panel/README.md`. Mockup desktop is the left 1920x1080 of DP-1 (5120x1440).
