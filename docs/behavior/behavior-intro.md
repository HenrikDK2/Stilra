# Desktop model

[Behavior map](behavior.md).

## Behavior

- Each workspace uses its selected tiling layout. Focus new window in opening slot; closing advances focus.
- Active/inactive outline: 2 logical px around committed geometry, no client shadows. Floating may follow inferred rounded corners; none fullscreen. Same geometry for layout, paint, hit tests.
- Never wait for resize: map first buffer, show last committed buffer during retile, crop/extend edges until resize commits.
- Directional focus: overlapping facing edges, else nearest centers; no wrap. Move swaps neighbor; focus follows.
- `focus-follows-mouse = yes` (default): real motion focuses, not geometry under stationary pointer. Click focuses either mode. Grabs/held buttons/exclusive layers block hover focus. Exclusive layers end popup grabs without deactivating focused window.
- Mod+F/client fullscreen share state: fill output, restore prior geometry on exit.
- Ten workspaces, one visible/output ([topology](behavior-display.md#outputs)). Switch immediately; send without following.
- Mod+W: live workspace previews with desktop blur. Tab/W cycles occupied workspaces; release opener modifiers or click selects, Escape returns. Keep empty desktop unchanged. Drag + Shift+Tab carries window through numbered workspaces. Explicit bind/none overrides default.
- External launchers use keyboard-interactive layer-shell overlays. Positive exclusive zones reserve anchored edge incl. margin.

## Trace contract

- [Trace format](../architecture/trace-contract.md). Session .profile socket: `start`, `stop`, `status`, `dump [absolute-directory]`; STILRA_PROFILE=1 records startup. Dump: wm.trace.json, frames.jsonl, session.json. Commands reach registered components.
