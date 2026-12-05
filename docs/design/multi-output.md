# Multiple outputs

Per-output capture sources and picker remain open.

## Starting point

One output: `State.w/h` (physical size), `State.scale`, one `frame`, one `dirty`, one `wl_output` global (`WM-1`), `wm_core::focus::Desktop` with one usable area and one visible workspace. `resize_output` (nested host resize) and `set_output_scale` (config reload) already rebuild everything that depends on size and scale.

## Model

- Output list `State.outputs: Vec<Output>` (`output/outputs.rs`): name, physical rectangle in the canvas, logical position, logical size, scale, refresh, `wl_output` global id. Never empty while running; index 0 is the primary output.
- Canvas: the compositor frame covers all outputs. Outputs are packed left to right in the canvas in order of logical position (x, then y), top aligned; canvas size `State.w/h` = (sum of widths, max height). One output: canvas = output, nothing changes.
- Canvas coordinates stay the only internal coordinates: window rectangles, damage, surface images, effects. The renderer, damage tracking, effect cache and capture copy need no per-output code; per-output work is a crop of the canvas.
- Global logical space: what clients see. Each output has a logical position (config `position`, else placed right of the previous output) and logical size = physical / scale. `wl_output.geometry` and `xdg_output.logical_position` report it. Logical <-> canvas mapping is per output (`Output::to_canvas`, `Output::to_logical`).
- Per-output damage: `dirty` clipped to the output's canvas rectangle. A backend presents an output only when its clip is non-empty; frame callbacks and presentation feedback go to surfaces on presented outputs.
- Per-output color/HDR: each headless output and each nested output with host support selects SDR or PQ. The color stages convert dirty pixels within the corresponding output rectangles.

## Workspaces and focus

- Sway-like: each output shows one workspace; `Desktop` holds one `Monitor { area, workspace }` per output and a focused monitor.
- Startup: output `i` shows workspace `i + 1`.
- Switch to workspace `n`: shown on another output -> focus that output; else show it on the focused output.
- Send window: as today, target workspace keeps its output; visible target retiles there.
- Move window across: `Mod+Shift+Left/Right` at the edge of an output and dragging a floating window across sends it to the neighbour output's workspace.
- Focus follows pointer crossing: entering another output focuses it (and its focused window with focus-follows-mouse).
- Fullscreen fills the window's output.

## Pointer

- Position in global logical space, `f64`. Motion deltas are logical; physical position = mapping through the output under the pointer. Moves are clamped to the union of output rectangles, so the pointer crosses where outputs touch and slides along edges where they do not.

## Layer shell

- `get_layer_surface(output)`: the named output; `null` = focused output. Bounds and exclusive zones are per output; each monitor has its own usable area.
- Companions (panel, wallpaper) create one surface per `wl_output` and follow global add/remove (`stilra-wlclient` output tracker).

## Scale

- Each output has its own scale. A surface uses the scale of the output it overlaps most (`wp_fractional_scale_v1.preferred_scale`, `wl_surface.preferred_buffer_scale`, `wl_surface.enter/leave` per overlapped output). Buffers are placed at the surface's output scale; a window straddling outputs is drawn at its own scale on both.

## Protocol objects

- One `wl_output` global per output, global data = output id. Removal: `remove_global`, objects stay inert until clients release them.
- `xdg_output`: per output logical position, size, name.
- Capture: output sources per output (crop of the canvas); the picker lists outputs.

## Hotplug

- Add: new `Output`, canvas re-packed, frame reallocated, every output damaged, new global, monitor gets the lowest hidden empty workspace.
- Remove: global removed, its workspace (and hidden workspaces bound to it) move to the primary output, hidden; windows keep their workspace. Its layer surfaces move to the primary output (companions without per-output handling keep working). Pointer moves inside the remaining union.
- Headless test path: config `output NAME { enabled = no }` on reload runs the same remove path.

## Config

- `output { ... }`: applies to every output (today's syntax).
- `output NAME { scale, position = X,Y, mode = WxH@Hz, hdr, enabled }`: one output; named settings win.

## Backends

- Headless: `--outputs N` creates `WM-1..WM-N`, each `--size`. Dumps write the whole canvas; trace line `output NAME canvas X,Y WxH logical X,Y scale S` per output tells flows where each output is.
- KMS: plan every connected connector, assign CRTCs, each scans out its canvas crop. Dry run only (`--dry-run`/fake device); no DRM master, modeset or commit.
- Nested: one host window per output with its own buffer releases and frame callbacks.

## Phases

1. Output list in State with one output; wl_output global per output; no behavior change.
2. Headless `--outputs N`; canvas packing; trace lines; per-output damage clip.
3. Workspaces, focus, pointer and window moves across outputs.
4. Layer shell per output; panel and wallpaper per output.
5. Per-output scale; preferred scale by largest overlap.
6. KMS multi-connector planning, dry run.
7. Nested: one host window per output.
