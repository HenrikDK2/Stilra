# Launching and capture

## Seek

- Mod+Space opens Seek on demand; dismiss to exit. Explicit launcher commands win (see [config precedence](behavior-config.md#top-level-settings)).
- Center on focused output; fit short outputs.
- Catalogs accept regular desktop entries of up to 1 MiB, including symlinks to them.
- Apps first, then visible files/folders; exact > prefix > substring > typo, usage tie-break. Parent-path narrowing, icons/thumbnails, keyboard navigation, open selected result.
- Hold Ctrl to show Open folder. Ctrl+Enter opens the parent of the selected file, folder or app’s .desktop file when available.
- Keep old rows while filtering; select top result. Unchanged top item keeps its highlight (no fade/flash/missing frame). Early Enter waits for results.
- Local arithmetic (+ - * / % ^, parentheses); Enter/Copy copies. Respect reduced motion.
- Optional stilra-seek; disable via programs.stilra.components.stilra-seek.

## Screenshots

- First noninteractive portal shot needs app consent. Print opens frozen-output editor; Shift+Print saves output under pointer; neither invokes portal.
- Exclusive editor input ends other grabs. Select region/window/output; arrows adjust crop, Shift+arrows resize. Options: delay, cursor, save location.
- Selection/crop, draw, text, blur, pixelate with contextual controls. Copy/Ctrl+C exports PNG and closes (clipboard persists); Save/Ctrl+S/Enter writes PNG; Escape cancels.
- Optional screenshot component; shortcuts inert if absent.

## Screen sharing

Requires session D-Bus, PipeWire, WirePlumber and xdg-desktop-portal configured for Stilra. **Mod+Shift+P** toggles private mode; **Mod+Shift+X** stops every capture.

- ScreenCast picker: app/allowed source types, aspect-fit window/display previews, search, keyboard navigation, cancel, source options; enforce permissions.
- Direct consent identifies process; Deny initially focused. Request/session/persistent grants ([restore](behavior-session.md#restore-data)); revoke and stop one/all sessions in Sharing. Region ≥64×64 logical px; window-pinned crop, cursor options, color loupe.
- The panel's LIVE indicator opens the active-share list. LIVE + inset capture ring mark visible shared sources, not one-shot shots. Exclude ring from capture; hide when paused/private/closed/stopped/locked. Placeholder order: private > closed source > pause. Exclusions cover streams/thumbnails/screenshots.

## Global shortcuts

- GlobalShortcuts records a key or mouse button with modifiers. Bare left/right and wm shortcuts are reserved. Search after six or Ctrl+F. The prompt controls background access only. Deny/Escape keeps native input and focused portal activations for a verified Wayland client. Buttons also require pointer focus. Focus loss ends held local actions. Without verified credentials only native input remains.
- Global bindings consume press/release and can be remembered. Approval is skipped when every request matches a configured app, action, key and required modifiers or a remembered grant. Configuration may allow extra modifiers. The live binding takes precedence over a saved trigger in the editor. `stilra shortcuts` lists them; `stilra shortcuts manage [APP]` (sole app else list) edits/removes them, including mouse buttons for key-only app recorders.
- Mouse 4 and Mouse 5 use the physical `BTN_SIDE` and `BTN_EXTRA` events. Record the button alone for no modifiers or hold the required modifiers while recording. Click **Modifiers** (M on the selected row), check any allowed extras, or choose **Allow any additional modifiers**. Apply, then Save or Allow globally. Clear all extras for exact matching. Brackets indicate optional modifiers.
- Matching happens at press. Changing modifiers neither starts a missed press nor ends an activation. Release ends the same action once. Overlapping global triggers and combinations reserved by the compositor are refused. A primary button always requires a modifier.
- For Discord, use `stilra shortcuts manage APP` to replace a stale keyboard trigger for an existing action. Discord must register the action first. Wayland delivers pointer events to the focused client under the pointer. An approved global action receives portal Activated/Deactivated signals and a trigger description. The client controls its own recorder and may only accept keyboard input. See [Nix preferences](../nix/nix-setup.md#global-shortcuts).

## Configuration

Reload `screenshare`; new negotiations use current options. Ignore unknown keys.
- `direct = ask|allow|deny|@default` (ask default); [app rules](behavior-config.md#application-rules) override.
- `max-fps = auto|15..240`; `resize = fit|resize`; `stream-size = auto|native|half|1080p` (auto half above 3840 px width).
- `border`, `hide-notifications` yes|no: border controls ring; hide-notifications pauses eligible toast display/expiry during LIVE, restores still-open after.
- `remember = ask|never`: never disables saving/reusing portal and direct grants on startup/reload; explicit app rules still apply. `keepalive = off|duration` (off default) resends last buffer after configured idle.
- `exclude { }`: exactly one of `app-id`, `title`, `layer` (case-sensitive, leading/trailing `*`); `mode = mask|blur` (mask default, cosmetic blur app-ID only). Presets `exclude password-managers|notifications { }` mask only.
