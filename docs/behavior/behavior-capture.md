# Seek
- Mod+Space opens Seek on demand; dismiss to exit. Explicit launcher commands win.
- Center on focused output, fit short outputs, preserve custom launchers.
- Apps first, then visible files/folders; exact > prefix > substring > typo, usage tie-break. Parent-path narrowing, icons/thumbnails, keyboard navigation, open selected result.
- While filtering, keep old rows; select top result. Same top item: steady highlight (no fade/flash/missing frame). Early Enter waits for results.
- Local arithmetic (+ - * / % ^, parentheses); Enter/Copy copies. Respect reduced motion.
- Optional stilra-seek; disable via programs.stilra.components.stilra-seek.

# Screenshots
- First noninteractive portal shot needs app consent. Print opens frozen-output editor; Shift+Print saves output under pointer; neither invokes portal.
- Exclusive editor input ends other grabs. Select region/window/output; arrows adjust crop, Shift+arrows resize. Options: delay, cursor, save location.
- Selection/crop, draw, text, blur, pixelate with contextual controls. Copy/Ctrl+C exports PNG and closes (clipboard persists); Save/Ctrl+S/Enter writes PNG; Escape cancels.
- Optional screenshot component; shortcuts inert if absent.

# Screen sharing
- ScreenCast picker: app/allowed source types, aspect-fit window/display previews, search, keyboard, cancel, source options. Keep permission boundaries.
- Direct consent identifies process; Deny initially focused. Request/session/persistent grants, revoke and individual/all-session Stop in Sharing. Region ≥64×64 logical px; window-pinned crop, cursor options, color loupe.
- GlobalShortcuts records a key or mouse button with modifiers. Bare left/right and wm shortcuts are reserved. Search after six or Ctrl+F. The prompt controls background access only. Deny/Escape keeps native input and focused portal activations for a verified Wayland client. Buttons also require pointer focus. Focus loss ends held local actions. Without verified credentials only native input remains.
- Global bindings consume press and release and can be remembered. `stilra shortcuts` lists global bindings. `stilra shortcuts manage [APP]` (sole app else list) edits/removes them, including mouse buttons for apps with key-only recorders.
- LIVE + inset capture ring on visible shared sources, not one-shot shots. Exclude ring from capture; hide paused/private/closed/stopped/locked. Placeholder order: private > closed source > pause. Exclusions cover streams/thumbnails/screenshots.

# Configuration
Reload screenshare block; new negotiation uses current options. Ignore unknown keys.
- direct=ask|allow|deny (ask default), app rules override.
- max-fps=auto|15..240; resize=fit|resize; stream-size=auto|native|half|1080p (auto half above 3840 px width).
- border=yes controls ring; hide-notifications pauses eligible toast display/expiry during LIVE, restores still-open after.
- remember=never disables saving and reusing portal and direct grants on startup and reload. Explicit app rules still apply. Keepalive resends last buffer after configured idle (off default).
- exclude [preset] block: case-sensitive app-id/title/layer with leading/trailing `*`; mode=mask (default) or cosmetic blur (app-ID only). password-managers/notifications presets mask only.
