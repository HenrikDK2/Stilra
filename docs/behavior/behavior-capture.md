# Seek
- `Mod+Space` opens Seek on demand; dismissal exits. Explicit launcher commands win.
- Center search on focused output; fit short outputs, preserve custom launchers.
- Search applications first, then visible files/folders; rank exact, prefix, substring and typo matches, with usage as tie-breaker. Support parent-path narrowing, icons, thumbnails, keyboard navigation and opening selected results.
- Refiltering keeps the previous rows until the new query answers, and the selection follows the item on top: when it stays the same, its highlight is steady with no fade, flash or frame without it. Enter before the answer waits for it.
- Evaluate arithmetic locally (`+ - * / % ^`, parentheses); copy results with Enter or Copy. Respect reduced motion.
- Optional package `stilra-seek`; disable through `programs.stilra.components.stilra-seek`.

# Screenshots
- Portal first noninteractive screenshot requires app-specific consent. Print opens a frozen-output editor; Shift+Print saves the output under the pointer. Neither shortcut invokes the portal.
- Editor has exclusive input and ends other grabs. Select region, window or full output; adjust crop with arrows, resize with Shift+arrows. Options control delay, cursor and save location.
- Support selection/crop and drawing, text, blur and pixelation tools with contextual controls. Copy/Ctrl+C exports PNG and closes; Save/Ctrl+S/Enter writes PNG. Clipboard survives editor dismissal. Escape cancels.
- Optional `screenshot` component; shortcuts are inert if absent.

# Screen sharing
- ScreenCast portal requests open a picker identifying the requesting app and allowed source types. Show aspect-fit window/display previews; support search, keyboard navigation, cancellation and source options. Preserve permission boundaries.
- Direct capture consent identifies requesting process; Deny starts focused. Allow request/session/persistent grants; provide revocation and individual/all-session Stop in Sharing. Region requires 64×64 logical pixels; support window-pinned crop, cursor options and color loupe.
- GlobalShortcuts portal: the first-approval dialog records a key or a mouse button (not bare left/right) per shortcut; search appears past six shortcuts or on Ctrl+F. A bound button is consumed like a key bind: the client under the pointer receives no press or release. `stilra shortcuts` lists apps' shortcuts with triggers; `stilra shortcuts manage [APP]` (the only app, else a list) opens the same editor to re-record or Remove, for apps whose own UI records keys only.
- Indicate ongoing shares with LIVE and an inset capture ring on visible sources; one-shot screenshots do not count. Ring is excluded from capture and hidden when paused/private/closed/stopped/locked. Placeholder precedence: private, closed source, pause. Apply exclusions to streams, thumbnails and screenshots.

# Configuration
`screenshare { }` settings apply on reload; new negotiation uses current options. Unknown keys are ignored.
- `direct = ask|allow|deny` (default `ask`); app rules can override direct capture policy.
- `max-fps = auto|15..240`; `resize = fit|resize`; `stream-size = auto|native|half|1080p` (`auto`: half for widths above 3840 px).
- `border = yes` controls capture ring; `hide-notifications` pauses eligible toast display/expiry during LIVE capture; restore still-open notifications afterward.
- `remember = never` disables remembered grants; `keepalive` resends last buffer after configured idle duration (default off).
- `exclude [preset] { }` matches one case-sensitive `app-id`, `title` or `layer`, with leading/trailing `*`. `mode = mask` (default) or cosmetic `blur` (app-ID matches only); presets `password-managers` and `notifications` use mask only.
