# Overview

Expected behavior and configuration for Stilra components.

# Behavior
- Each workspace tiles with its selected layout. New windows focus and take their layout's opening slot; closing advances focus.
- Draw a 2-logical-pixel active/inactive outline around committed window geometry, excluding client shadows. Floating windows may follow inferred rounded corners; fullscreen has no outline. Use consistent geometry for layout, painting and hit testing.
- Never wait for client resize: map on first buffer and show the last committed buffer during retile, cropping or extending edges until the new size commits.
- Directional focus prefers overlapping facing edges, then nearest centers, without wrapping. Move swaps with the chosen neighbor; focus follows.
- `focus-follows-mouse = yes` (default) focuses on real motion, not geometry changes under a stationary pointer. Click focuses in either mode. Grabs, held buttons and exclusive layers prevent hover focus. Exclusive layers end popup grabs without deactivating the focused window.
- `Mod+F` and client fullscreen requests share state; fullscreen fills the output and restores prior geometry on exit.
- Ten workspaces; one visible per output. Switching shows the destination immediately; sending does not follow.
- `Mod+W` opens live workspace previews with whole-desktop blur. Cycle occupied workspaces with Tab/W; release the opener modifiers or click to select, Escape to return. Empty desktop stays unchanged. During drag, Shift+Tab carries the window through numbered workspaces. Explicit binding or `none` overrides the default.
- External launchers use keyboard-interactive layer-shell overlays. Positive exclusive zones reserve their anchored edge including margin.

# Trace contract
- See [trace format](../performance/trace.md). The session `.profile` socket accepts `start`, `stop`, `status`, `dump [absolute-directory]`; `STILRA_PROFILE=1` enables startup recording. Dumps include `wm.trace.json`, `frames.jsonl`, `session.json`; commands propagate to registered components.
