Role: worker. Read docs/workflow/worker.md once and the design language doc routed for Files UI (scripts task-context: Files, design-language).

```yaml
goal: in the Files grid a long file name is fully readable when the item is selected or focused, and renaming edits the name in place as wrapped text that looks like the rendered label, not a one-line input box
base: de68e38359bf1d1a00f39e70e94ea2f396f979af
owned: [packages/file-manager/files/src/app/grid.rs, packages/file-manager/files/src/app/grid, grid name painting under packages/file-manager/files/src/app/paint, grid rename under packages/file-manager/files/src/app/input, docs/behavior/behavior-files.md grid name lines, files/list-grid and rename journey cases, shots for the grid]
contracts: [docs/behavior/behavior-files.md, docs/workflow/verification.md#interactions-and-regressions]
acceptance:
  - owner report with screenshots - grid item "Bloodborne-Linux-x86_64.AppImage" shows two lines ending "…x86_64.A…" in a selection pill; renaming shows a single-line bordered input scrolled to "e-Linux-x86_64". Owner - "like other file managers, the text is fully visible when in focus. I don't like the input bar either, I want to be able to read the whole text like it would be rendered."
  - unselected items keep the current two-line truncated label (grid rows do not change height)
  - the selected or keyboard-focused item shows its whole name wrapped at the tile width over as many lines as needed (break at any character when a word is longer than the line, prefer breaks after - _ . and spaces); the expanded label overlays the items below with the selection pill behind all lines, never pushes the layout, and is clipped only by the view edge (scrolling keeps it reachable); multi-selection expands only the focused item
  - expansion and collapse transition (owner UI rule - interaction states always transition), same timing token as other Files selection transitions
  - rename in the grid - no bordered single-line field; the name is edited in place with the label's font, alignment and wrap width, all lines visible, a caret and selection highlight in the wrapped text, the stem selected on start (extension excluded) as today; the edit area grows and shrinks by line as the user types; Enter commits, Escape cancels, Home/End/arrows/Shift-selection/Up/Down between wrapped lines, mouse click places the caret, IME/compose still works if it does today
  - list view rename and names are unchanged
  - failure cases - a name with no break opportunities (200 chars), a name of one very wide glyph run, RTL or combining characters do not panic or overlap the icon; expanded label at the last row and at the view's bottom edge stays visible (scroll into view)
  - journey flows for select-shows-full-name and wrapped rename (type, wrap to a new line, commit, name on disk matches); shots at scale 1.15 and 1.5 of unselected, selected, renaming; lead reviews the shots - report their paths
gates: [scripts/dev/dev just gate --changed, scripts/dev/dev just journey files-trash files-viewer]
coordination: worker FA owns libs/services/desktop/src/appimage.rs and AppImage artwork. Known base failures in files-ops (pin_by_drag) and files-viewer (files/properties dropdown_edges_match) are the lead's; report other failures only. Perf workers own scripts/bench, wm-bench, libs/support/profile, packages/wm/wm/src/profile, packages/notifications, libs/protocol/wlclient.
```

## follow-ups

Lead: coordination update for FG. A new worker FV owns packages/file-manager/files/src/app/grid/thumbnails.rs, grid/thumbnails/ and thumbnail drawing (video film-strip frame). Do not edit those; your scope stays item names and rename.

---

Lead, FG not accepted yet: (1) shots are in your local .target; commit software-1.15 grid-name-{unselected,selected,renaming}.png under .agents/shots/fg/ on the branch (lead removes them at merge). (2) run break-check for grid_names (required, worker.md). (3) files-picker: base fails only "Files drag-off at (116, 30)" (5c5d392); state your failure line; if different (shared GridView/portal picker input.rs change), fix. (4) hdr-parity and portal failures: run each alone once and report pass/fail. (5) merge origin/main (04a81cf fixes files-viewer dropdown check) and rerun files-viewer so inspect_caption runs. Push, report.

---

Lead, FG: owner approved the design with one change. Expanded/renaming name text on the selection pill: white (same colour as unselected names), and the selected-text highlight in rename must be clearly visible on the pill (use the theme's text-selection colours with contrast; caret visible). Journey asserts text colour and that highlight differs from pill by a clear margin. Update the three shots in .agents/shots/fg/, run files-trash + break-check, push, report.
