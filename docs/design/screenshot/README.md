# Screenshot tool

Proposed design. Print opens a compositor overlay on a frozen desktop preview. Shift+Print skips the editor and saves the full output under the pointer. The portal Screenshot API keeps its own request and response path.

| State | Mockup |
| --- | --- |
| Region selected, with annotations and export controls | [region.png](region.png) |
| Window target under the pointer | [window.png](window.png) |
| Output target in a two-display layout | [output.png](output.png) |
| Save As folder picker | [save-as.png](save-as.png) |

Render [mockup.html](mockup.html) at 1000 × 640 with `?state=region`, `window`, `output` or `save-as`. Use the shared [panel tokens](../panel/README.md), compact toolbar buttons and the polkit card treatment for the folder picker. Amber indicates the active tool and crop. Keyboard focus has its own outline. Icon controls have accessible names and tooltips.

## Select

- Start in Region mode. Dim everything outside the candidate. Drag to draw a crop. After release, drag inside to move it or use any of the eight handles to resize it. Show exported width × height in physical pixels beside the crop. Keep controls and readout inside the output when the crop touches an edge.
- Switch to Window or Output in the mode strip. Hover highlights the visible window frame or complete display under the pointer. Click or Enter confirms that target and opens its annotation toolbar. Window capture uses the window and its decorations, with no overlapping windows baked in. Output capture uses the complete composed display.
- Tab reaches modes, tools and actions in visual order. With the crop focused, arrows move it by one logical pixel. Shift+Right/Down grow it one logical pixel and Shift+Left/Up shrink it, anchored at the top left. Moving or resizing a confirmed window or output crop switches it to Region and retains its source pixels.
- Dim all displays. Clamp a drag and its handles to the output where it started. Start a new drag on another output to change outputs. Pick windows by pointer, including windows spanning outputs. Output mode shows the connector name and native capture dimensions. Resolve Shift+Print at the pointer, falling back to the focused output if the pointer has no output. Closing the source display cancels and clears the preview.

## Annotate

- Provide Move/Resize, Arrow, Rectangle, Ellipse, Pen, Highlighter, Text and Blur/Pixelate. Keep marks anchored to source pixels and clip them at the crop boundary. A drag creates one shape or stroke. Text opens an inline editor. Color and stroke width apply to the selected mark or become defaults for the next mark. The blur tool offers Blur or Pixelate and a strength control in place of color and width.
- Undo and Redo step through committed mark edits with buttons or Ctrl+Z and Ctrl+Shift+Z. Editing text uses normal text shortcuts until committed. Export flattens marks and effects into the PNG. The crop outline, handles, readout, toolbar and cursor stay outside the exported pixels.
- Place the toolbar below the selection, then above or against an output edge when space runs out. Wrap it into tool and action rows on narrow outputs.

## Export

- **Copy** (Ctrl+C) is secondary and puts the PNG on the clipboard as `image/png`. **Save** (Ctrl+S or Enter after confirming the selection) is the accent action and writes to `~/Pictures/Screenshots`. Copy leaves the editor open for further edits or a later save. Successful Save closes the editor. Disable both actions until a nonempty selection exists.
- Ctrl+Shift+S or **Save As…** in the Save button’s context menu opens a folder picker for this export. The dialog shows the current path and folders with Cancel and Save here. Escape closes the folder picker or inline editor first. Escape from the capture overlay discards the session.
- Use local time in the filename and add a suffix on collision. Notify after successful export. On failure, keep the edit open and report which action failed.

## Implementation boundary

wm owns the overlay, display selection, input routing and capture timing. Shared libraries own selection geometry, annotation tools and PNG encoding. Reuse the still capture path and shared toolkit widgets. Capture before the overlay appears. Repaint only changed overlay areas and perform export work off the compositor event loop. Keep the frozen pixels until export or cancellation.

Headless flows should cover a dragged crop and PNG dimensions, click and Enter target selection, cancellation, full-output capture, output-edge clamping, and matching clipboard and file bytes after annotations.
