# Config

## Sources and precedence
- Read `--config FILE` or `$XDG_CONFIG_HOME/stilra/config` (default `~/.config/stilra/config`). Missing explicit path is an error; missing default path installs embedded defaults atomically, or uses them in memory. `STILRA_DEFAULT_CONFIG` can supply a system file when user config is absent.
- Home Manager precedence: `config.managed`, existing user choices in `config`, then `config.local`. Unchanged old generated defaults inherit managed values. Explicit `--config` selects that file alone. Settings controls write changed keys to the local overlay; preserve unrelated text and managed sources. Restart when enabling/removing management or switching from system fallback to newly created user file.
- Seed user writes from system defaults; explicit custom files are edited in place. Components may install missing blocks atomically when writable. Greeter uses selected account's managed precedence, 1 MiB read cap and home-relative wallpaper.
- `wm --default-config` prints defaults; `@default` delegates to backend/base palette where supported.

## Syntax
`name = value`; `name [label] { ... }`; one setting per line. `#` starts comments outside quotes and color literals. Unknown names are errors unless documented otherwise; removed top-level settings (`nested-host-key`) are ignored so older generated configs keep loading. Problems name file and line, the expected kind of setting and a spelling suggestion; `config.managed` problems point to the Nix settings it is generated from.

## Top-level settings
- `panel`, `wallpaper`, `window`, `theme`, `animations`, `idle`, `screenshare`, `files`, `image-viewer`, `input NAME`, `gestures`: see component behavior. Component-owned keys may warn or be ignored by wm.
- `terminal`, `launcher`, `bell`: argv commands without shell. Terminal/launcher precedence is CLI, environment, config, built-in. Default terminal Alacritty then Foot; launcher Seek when installed. `bell-flash = off` by default.
- `focus-follows-mouse`, `workspace-swipe`, `keyboard-layouts`, `keyboard-keymap`, `allow-tearing`: see input and display behavior.
- `focus-indicator = context|always|off` (default context; `@default` is context) and `focus-indicator-style = outline|handle` (default handle): see [windowing](behavior-windowing.md#focus-indicator). Reload applies live.
- `profile-auto-dump = on|off` (default on); active recordings dump after three misses in 1 s or a frame over four refresh periods; one dump per 5 min, retain 20.
- Report action: `report` (default Mod+Shift+F11) writes the issue-report zip.
- Profile actions: the profile toggle action (default Mod+Shift+F12) saves the whole session under STILRA_PROFILE=1, else records 30 s; profile-dump is an alias.
- `profile-session-max = MiB` (default 2048, 16–1048576): disk cap for the `STILRA_PROFILE=1` session recording in `~/.local/state/stilra/profiles/session-<boot>-<pid>/`; the oldest segments are pruned first and the report shows a marker.
- `output { }` sets common display settings; `output NAME { }` overrides one output. See [display](behavior-display.md).
- `gaps { inner, outer }`: nonnegative logical pixels, default zero. Apply before layout; ignore for fullscreen/floating. Layout-specific gaps override common gaps.
- `layout NAME`, `keybinds`, `app ID` and `app tag:NAME` define layout, shortcut and application policy.

## Layout rules
- `columns`: normalized percentages or weights; `fill`: opening column order (ordinal/index or left/middle/right); `extra`: further windows; `empty = collapse|keep` (default collapse).
- Stack windows evenly within columns. Each workspace remembers its layout; explicit layouts replace built-ins, first is default.
- Automatic default at aspect ratio ≥3: centered (25/50/25, master middle, next right/left alternating); otherwise master-stack (one full area, then left master/right stack). Preserve manual selections and reservations across layout changes.

## Keybinding rules
- `<combo> = <action>` overrides defaults; `none` removes. Modifiers `Mod`, `Super`, `Alt`, `Ctrl`, `Shift`; US key name, XF86 name or evdev `code<N>`.
- Actions: `terminal`, `launcher`, `spawn <command>`, `focus|move left|right|up|down`, `fullscreen`, `float`, `layout next|prev`, `keyboard-layout next`, `panel clock|status`, `workspace|send 1..10`, `workspace overview`, `close`, `exit`, `share private|stop`, `screenshot region|output`, `none`. Spawn resolves program on load and runs argv without shell.

## Application rules
- Match case-sensitive app ID, X11 class or `tag:NAME` with wildcard at either end. Tags apply to placement and effects, not key forwarding or autostart.
- `floating`, `opacity`, `blur`, `frost`, border colors set window policy. `workspace = 1..10`; `silent = yes` prevents workspace/focus switch and activation token.
- `tile-slot = 1..32` requires explicit workspace. First matching tiled window claims a free reservation; never wait for earlier slots. Minimize/float retain claim; unmap, move drag or send release it. Preserve slot order, support swaps/manual drops and release removed reservations on reload.
- `start = <command> [flags...]`, `delay = <duration>` (ms/s/m): quoted argv, no shell. Equal deadlines follow config order. Reload starts new pairs once, cancels removed pending work and preserves running apps.
- `global-keys` forwards to unfocused apps unless wm binding wins; `exclusive-keys` wins over wm and focused client. Releases follow press recipients and unmap clears held keys.
- `panel-control = allow|deny` (default deny) lets an unsandboxed client whose connect-time executable basename is the block pattern send `wm_panel_v1` requests (e.g. `set_mode`); otherwise only the wm-launched panel may.
- `share-direct = ask|allow|deny` matches executable basename; precedes saved approval and global direct policy. Reject non-UTF-8 paths; newline-bearing approvals are not persisted. `share-dmabuf = yes` permits portal DmaBuf for the app (default MemFd only).

## Default config reference

Full reference via `config.defaults`; for scoped work choose the matching group.

## Default value conventions
The generated file lists real defaults only; unset keys keep the built-in value and `@default` means unset. Durations: `30s`, `4m`, `150ms`.

## Default general and input settings
- Top level: `allow-tearing`, `wallpaper` on|off; `focus-follows-mouse` yes|no; `workspace-swipe` yes|no|`@default` (yes); `bell` argv|`@default` (silent); `bell-flash` on|off|`@default` (off); `keyboard-layouts` comma-separated XKB names|`@default` (`XKB_DEFAULT_LAYOUT`); `keyboard-keymap` path|`@default` (compile layouts); `panel` on|off|`@default` (start when installed); `terminal`, `launcher` argv.
- `idle`: `dim` 4m, `lock` 5m, `screen-off` 10m, `suspend` off (positive duration|off); `on-battery` 100% (10%..100% timeout scale); `inhibit-fullscreen` no.
- `window`: `opacity` 100% (0%..100%); `blur` 0 (0..65535 px); `frost` 0% (0%..100%); `tile-drag-key` Shift (either Shift, or a key other than Escape).
- `animations`: `enabled` yes; `speed` 1.0 (0.1..10); `open` ease-out 160ms, `close` ease-out 140ms, `retile` ease-out 180ms, `workspace` ease-out 200ms, `focus` ease 150ms. Motion is `off` or `linear|ease|ease-in|ease-out|ease-in-out` plus duration.
- `app`: `global-keys`, `exclusive-keys` comma-separated combos; `start` argv; `delay` duration; `workspace` 1..10; `tile-slot` 1..32; `silent`, `floating`, `share-dmabuf` yes|no; `share-direct` ask|allow|deny; `opacity`, `blur`, `frost` as `window`.
- `input NAME`: `accel` adaptive|flat; `speed` -1..1; `natural-scroll`, `tap`, `left-handed`, `disable-while-typing` yes|no; `scroll-method` two-finger|edge|on-button-down|none; `repeat-rate` 1..200; `repeat-delay` 50..5000 ms; `output` connector for an absolute device.

## Default output settings
- `output`: `scale` 0.5..4 in 1/120 steps|`@default` (backend); `xwayland-scale` native|upscale; `xwayland-acceleration` auto|off (auto: Xwayland glamor/DRI3 when a render node exists, one shm retry if it fails to start; off: always `-shm`; applies at next Xwayland start); `peak`, `min` nits|`@default` (backend metadata); `reference-white` 80..1000 nits|auto|`@default` (EDID, else 300); `vividness` 0%..100% (0%); `brightness` 10%..100% (100%); `night-temperature` 1700..6500 K|`@default` (off); `night-from`, `night-to` HH:MM|sunrise|sunset|`@default` (no schedule); `latitude` -90..90, `longitude` -180..180 (sun times); `night-fade` duration|`@default` (30m); `icc` RGB ICC v2/v4 path|`@default`. `output NAME` adds `enabled` yes|no, `position` X,Y (-65535..65535), `mode` WxH[@HZ], `hdr` yes|no, `vrr` off|on|auto, `transform` normal|90|180|270|flipped|flipped-ANGLE.

## Default panel and theme settings
- `panel`: `enabled` yes|no|`@default` (follow top-level `panel`); `font`, `mono` installed family or font path (Inter, Noto Sans Mono); `clock` 12h|24h; `week` iso|none; `dock` space-separated desktop IDs, `""` none, `@default` installed terminal, browser and file manager; `icon-theme` (Papirus-Dark); `tray`, `mic-mute-sound`, `do-not-disturb` yes|no; `tray-hidden`, `tray-order` space-separated item IDs.
- `theme`: `frost` on|off (off uses opaque fills). Colors are `#rrggbb`, `#rrggbbaa` or `@default`: `accent`, `accent-ink`, `accent-text`, `accent-soft`, `text-1`..`text-3`, `glass`, `popover`, `card`, `hover`, `separator`, `border`, `highlight`, `shadow`, `focus`, `ws-empty`, `ws-occupied`, `ws-active`, `toggle-off`, `slider-track`, `badge`, `danger`, `rec`, `on-rec`, `success`, `outline-active` (follows accent), `outline-inactive`, `tile-preview` (follows glass), `banner-text`, `banner-muted`, `banner-accent`, `banner-background`, `lock-background`, `greeter-background`, `lock-scrim`, `overlay-scrim`, `region-scrim`, `region-guides`, `loupe-outer`, `loupe-inner`, `share-separator`, `desktop-background`, `bell-flash`.

## Default wallpaper and capture settings
- `wallpaper`: `path` image or directory|`@default` (solid); `mode` fill|fit|stretch|center|tile|solid; `color` `#rrggbb`; `interval` positive duration|`@default` (no rotation); `order` random|sorted; `transition` none|fade|slide|wipe; `duration` 600ms.
- `screenshare`: `direct` ask|allow|deny|`@default` (ask); `max-fps` 15..240|auto; `resize` fit|resize; `stream-size` auto|native|half|1080p; `border`, `hide-notifications` yes|no; `remember` ask|never; `keepalive` off|duration. `exclude { }` takes exactly one of `app-id`, `title`, `layer` (case-sensitive, `*` at either end) and `mode` mask|blur (blur for `app-id`); `exclude password-managers|notifications { }` are presets.

## Validation and reload
- `wm --check-config [file]` (`--check`): 0/1, no startup/writes. Report all errors with file/line/column, offending source and suggested fix.
- Reload valid saves/replacements without polling; retain layouts by name, fall back if removed. Invalid startup uses embedded defaults; invalid reload retains config and shows notice until corrected.
- Missing configured commands identify setting, program and config path; unavailable built-in launcher is silent.

## Key files
- `.desktop` entries, `mimeapps.list`-style associations and icon-theme `index.theme` are read by one lenient scanner of `[Group]` headers and `key=value` lines: the first `=` splits, keys and values are trimmed, CRLF is accepted. Blank lines, `#` comments, unterminated headers and lines without `=` are skipped, never an error.
