# Seek
- Mod+Space starts Seek on demand; dismissal exits. Explicit launcher commands win.
- Center on focused output, fit short outputs, preserve custom launchers.
- Apps first, then visible files/folders; exact > prefix > substring > typo, usage tie-break. Parent-path narrowing, icons/thumbnails, keyboard navigation, open selected result.
- During refilter keep old rows; select top result. Same top item keeps steady highlight (no fade/flash/missing frame). Early Enter waits for answer.
- Local arithmetic (+ - * / % ^, parentheses); Enter/Copy copies. Respect reduced motion.
- Optional stilra-seek; disable via programs.stilra.components.stilra-seek.

# Screenshots
- First noninteractive portal shot needs app consent. Print opens frozen-output editor; Shift+Print saves output under pointer; neither invokes portal.
- Exclusive editor input ends other grabs. Select region/window/output; arrows adjust crop, Shift+arrows resize. Options: delay, cursor, save location.
- Selection/crop, draw, text, blur, pixelate with contextual controls. Copy/Ctrl+C exports PNG and closes (clipboard persists); Save/Ctrl+S/Enter writes PNG; Escape cancels.
- Optional screenshot component; shortcuts inert if absent.

# Screen sharing
- ScreenCast picker identifies app/allowed source types. Aspect-fit window/display previews; search, keyboard, cancel, source options; preserve permission boundaries.
- Direct consent identifies process; Deny initially focused. Request/session/persistent grants, revoke and individual/all-session Stop in Sharing. Region ≥64×64 logical px; window-pinned crop, cursor options, color loupe.
- GlobalShortcuts: first approval records key/mouse button (not bare left/right) per shortcut. Search after six or Ctrl+F. Bound buttons consumed like keys (no client press/release). `stilra shortcuts` lists apps/shortcuts/triggers; `stilra shortcuts manage [APP]` (sole app else list) re-records/Removes in same editor, for apps with key-only UI.
- LIVE + inset capture ring on visible sources during shares, not one-shot shots. Exclude ring from capture; hide paused/private/closed/stopped/locked. Placeholder order: private > closed source > pause. Exclusions apply streams/thumbnails/screenshots.

# Configuration
screenshare block reloads; new negotiation uses current options. Ignore unknown keys.
- direct=ask|allow|deny (ask default), app rules override.
- max-fps=auto|15..240; resize=fit|resize; stream-size=auto|native|half|1080p (auto half above 3840 px width).
- border=yes controls ring; hide-notifications pauses eligible toast display/expiry during LIVE, restores still-open after.
- remember=never disables saved grants; keepalive resends last buffer after configured idle (off default).
- exclude [preset] block: case-sensitive app-id/title/layer with leading/trailing `*`; mode=mask (default) or cosmetic blur (app-ID only). password-managers/notifications presets mask only.
