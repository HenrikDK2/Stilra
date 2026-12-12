# Overview

Stilra behavior and configuration.

# Behavior
- Each workspace tiles with its selected layout. New windows focus in the layout's opening slot; closing advances focus.
- Active/inactive outline: 2 logical px around committed geometry, excluding client shadows. Floating may follow inferred rounded corners; none fullscreen. Layout, paint and hit tests share geometry.
- Never wait for resize: map first buffer; show last committed buffer during retile, cropping/extending edges until resize commits.
- Directional focus: overlapping facing edges first, then nearest centers, no wrap. Move swaps with chosen neighbor; focus follows.
- `focus-follows-mouse = yes` (default): real motion focuses, not geometry under stationary pointer. Click focuses either mode. Grabs/held buttons/exclusive layers block hover focus. Exclusive layers end popup grabs without deactivating focused window.
- Mod+F/client fullscreen share state; fill output, restore prior geometry on exit.
- Ten workspaces, one visible/output. Switch immediately; send without following.
- Mod+W: live workspace previews with desktop blur. Tab/W cycles occupied workspaces; release opener modifiers or click selects, Escape returns. Empty desktop unchanged. Drag + Shift+Tab carries window through numbered workspaces. Explicit bind/none overrides default.
- External launchers use keyboard-interactive layer-shell overlays. Positive exclusive zones reserve anchored edge incl. margin.

# Trace contract
- [Trace format](../performance/trace.md). Session .profile socket: `start`, `stop`, `status`, `dump [absolute-directory]`; STILRA_PROFILE=1 records startup. Dump: wm.trace.json, frames.jsonl, session.json. Commands reach registered components.
