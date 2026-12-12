# Config

## Sources and precedence
- Read `--config FILE` or `$XDG_CONFIG_HOME/stilra/config` (default `~/.config/stilra/config`). Missing explicit file is an error. If default is missing, install embedded defaults atomically or use in memory. `STILRA_DEFAULT_CONFIG` supplies a system file when user config is absent.
- Home Manager precedence (lowest first): `config.managed`, user choices in `config`, `config.local`. Unchanged old generated defaults inherit managed values. `--config` uses only that file. Settings write changed keys to local overlay, keep other text/managed sources. Restart on management change or system fallback → new user file.
- Seed writes from system defaults; edit explicit custom files in place. Add missing component blocks atomically if writable. Greeter: selected account's managed precedence, 1 MiB read cap, home-relative wallpaper.
- `wm --default-config` prints defaults; `@default` delegates to backend/base palette where supported.

## Syntax
`name = value`; `name [label] { ... }`; one setting per line. `#` starts comments outside quotes and color literals. Reject unknown names unless documented; ignore removed top-level keys (`nested-host-key`) for old configs. Errors show file/line, expected kind, spelling tip; `config.managed` errors point to source Nix settings.

## Top-level settings
- `panel`, `wallpaper`, `window`, `theme`, `animations`, `idle`, `screenshare`, `files`, `image-viewer`, `input NAME`, `gestures`: see component behavior. wm may warn or ignore component keys.
- `terminal`, `launcher`, `bell`: argv, no shell. Terminal/launcher: CLI > env > config > built-in. Default Alacritty then Foot; Seek if installed. `bell-flash = off` default.
- `focus-follows-mouse`, `workspace-swipe`, `keyboard-layouts`, `keyboard-keymap`, `allow-tearing`: see input and display behavior.
- `focus-indicator`, `focus-indicator-style`: [windowing](behavior-windowing.md#focus-indicator); `@default` means context. Live reload.
- `profile-auto-dump = on|off` (default on); active recordings dump after three misses in 1 s or a frame over four refresh periods; one dump per 5 min, retain 20.
- `report` (Mod+Shift+F11): issue-report zip. Profile toggle (Mod+Shift+F12): whole session with STILRA_PROFILE=1, else 30 s; profile-dump alias. [Keybindings](behavior-input.md#keybindings), [profiling](../performance/profiling.md).
- `profile-session-max = MiB` (2048 default, 16–1048576): continuous recording cap; see [idle budget](../performance/profiling.md#idle-budget-cpu-and-wakeups).
- `output { }`: common settings; `output NAME { }`: per-output overrides. See [display](behavior-display.md).
- `gaps { inner, outer }`: nonnegative logical pixels (default zero), before layout; ignore for fullscreen/floating. Layout-specific gaps override common.
- `layout NAME`, `keybinds`, `app ID` and `app tag:NAME` define layout, shortcut and application policy.

## Layout rules
- `columns`: normalized percentages or weights; `fill`: opening column order (ordinal/index or left/middle/right); `extra`: further windows; `empty = collapse|keep` (default collapse).
- Even stacks per column. Workspaces remember layout; explicit layouts replace built-ins, first is default.
- Auto default aspect ≥3: centered (25/50/25, master middle, alternate right/left); else master-stack (one full area, then left master/right stack). Keep manual selections/reservations across layout changes.

## Keybinding rules
- `<combo> = <action>` overrides defaults; `none` removes. Modifiers `Mod`, `Super`, `Alt`, `Ctrl`, `Shift`; US key name, XF86 name or evdev `code<N>`.
- Actions: `terminal`, `launcher`, `spawn <command>`, `focus|move left|right|up|down`, `fullscreen`, `float`, `layout next|prev`, `keyboard-layout next`, `panel clock|status`, `workspace|send 1..10`, `workspace overview`, `close`, `exit`, `share private|stop`, `screenshot region|output`, `none`. Spawn resolves program on load and runs argv without shell.

## Application rules
- Case-sensitive match: app ID, X11 class or `tag:NAME`, wildcard at either end. Tags apply to placement and effects, not key forwarding or autostart.
- `floating`, `opacity`, `blur`, `frost`, border colors set window policy. `workspace = 1..10`; `silent = yes` prevents workspace/focus switch and activation token.
- `tile-slot = 1..32` needs explicit workspace. First matching tiled window claims free reservation; never wait for earlier slots. Minimize/float retain; unmap, move drag/send release. Preserve order, swaps/manual drops; release removed reservations on reload.
- `start = <command> [flags...]`, `delay = <duration>` (ms/s/m): quoted argv, no shell. Equal deadlines use config order. Reload starts new pairs once, cancels removed pending starts, keeps running apps.
- `global-keys` forwards to unfocused apps unless wm binding wins; `exclusive-keys` wins over wm and focused client. Releases follow press recipients and unmap clears held keys.
- `panel-control = allow|deny` (default deny) allows `wm_panel_v1` requests (e.g. `set_mode`) from unsandboxed clients whose executable basename at connect matches the block pattern; otherwise wm-launched panel only.
- `share-direct = ask|allow|deny` matches executable basename; precedes saved approval and global direct policy. Reject non-UTF-8 paths; don't save approvals with newlines. `share-dmabuf = yes` permits portal DmaBuf for the app (default MemFd only).

## Default config reference

Full reference via `config.defaults`; for scoped work choose the matching group.

## Default value conventions
Generated file: real defaults only. Unset keeps built-in; `@default` means unset. Durations: `30s`, `4m`, `150ms`.

## Default general and input settings
- Top level: `allow-tearing`, `wallpaper` on|off; `focus-follows-mouse` yes|no; `workspace-swipe` yes|no|`@default` (yes); `bell` argv|`@default` (silent); `bell-flash` on|off|`@default` (off); `keyboard-layouts` comma-separated XKB names|`@default` (`XKB_DEFAULT_LAYOUT`); `keyboard-keymap` path|`@default` (compile layouts); `panel` on|off|`@default` (start when installed); `terminal`, `launcher` argv.
- `idle`: `dim` 4m, `lock` 5m, `screen-off` 10m, `suspend` off (positive duration|off); `on-battery` 100% (10%..100% timeout scale); `inhibit-fullscreen` no.
- `window`: `opacity` 100% (0%..100%); `blur` 0 (0..65535 px); `frost` 0% (0%..100%); `tile-drag-key` Shift (either Shift, or a key other than Escape).
- `animations`: `enabled` yes; `speed` 1.0 (0.1..10); `open` ease-out 160ms, `close` ease-out 140ms, `retile` ease-out 180ms, `workspace` ease-out 200ms, `focus` ease 150ms. Motion is `off` or `linear|ease|ease-in|ease-out|ease-in-out` plus duration.
- `app`: `global-keys`, `exclusive-keys` comma-separated combos; `start` argv; `delay` duration; `workspace` 1..10; `tile-slot` 1..32; `silent`, `floating`, `share-dmabuf` yes|no; `share-direct` ask|allow|deny; `opacity`, `blur`, `frost` as `window`.
- `input NAME`: `accel` adaptive|flat; `speed` -1..1; `natural-scroll`, `tap`, `left-handed`, `disable-while-typing` yes|no; `scroll-method` two-finger|edge|on-button-down|none; `repeat-rate` 1..200; `repeat-delay` 50..5000 ms; `output` connector for an absolute device.

## Default output settings
- `output`: `scale` 0.5..4 in 1/120 steps|`@default` (backend); `xwayland-scale` native|upscale; `xwayland-acceleration` auto|off (auto: Xwayland glamor/DRI3 when a render node exists, one shm retry if it fails to start; off: always `-shm`; applies at next Xwayland start); `peak`, `min` nits|`@default` (backend metadata); `reference-white` 80..1000 nits|auto|`@default` (EDID, else 300; [HDR white precedence](behavior-display.md#hdr-white-and-brightness)); `sdr-gamut` native|srgb (native default); `hdr-metadata` average|content|none (average default); `vividness` 0%..100% (0%); `brightness` 10%..100% (100%, SDR white/MaxFALL only in HDR); `night-temperature` 1700..6500 K|`@default` (off); `night-from`, `night-to` HH:MM|sunrise|sunset|`@default` (no schedule); `latitude` -90..90, `longitude` -180..180 (sun times); `night-fade` duration|`@default` (30m); `icc` RGB ICC v2/v4 path|`@default`. `output NAME` adds `enabled` yes|no, `position` X,Y (-65535..65535), `mode` WxH[@HZ], `hdr` on|auto|off (yes/no aliases), `vrr` off|on|auto, `transform` normal|90|180|270|flipped|flipped-ANGLE.

## Default panel and theme settings
Full panel/theme reference; load only the affected settings for scoped work.

### Panel settings
- `panel` (defaults first): `enabled` yes|no|`@default` (follow top-level `panel`; no stops panel, as does `panel = off`); `font`/`mono`: family or .ttf/.otf path (Inter/Noto Sans Mono); `clock` 24h|12h; `week` iso|none (calendar week numbers); `dock`: ordered space-separated desktop IDs, `""` none, `@default` first installed terminal, browser, file manager (prefers files); `icon-theme` Papirus-Dark (freedesktop app icons); `tray` yes|no (StatusNotifier in Stilra session); `mic-mute-sound` yes|no (key/panel mute or unmute cue); `do-not-disturb` no|yes; `tray-hidden`/`tray-order`: space-separated StatusNotifier IDs (empty default; order is priority).

### Theme settings
- `theme`: `frost` on|off (off uses opaque fills). Colors are `#rrggbb`, `#rrggbbaa` or `@default`: `accent`, `accent-ink`, `accent-text`, `accent-soft`, `text-1`..`text-3`, `glass`, `popover`, `card`, `hover`, `separator`, `border`, `highlight`, `shadow`, `focus`, `ws-empty`, `ws-occupied`, `ws-active`, `toggle-off`, `slider-track`, `badge`, `danger`, `rec`, `on-rec`, `success`, `outline-active` (follows accent), `outline-inactive`, `tile-preview` (follows glass), `banner-text`, `banner-muted`, `banner-accent`, `banner-background`, `lock-background`, `greeter-background`, `lock-scrim`, `overlay-scrim`, `region-scrim`, `region-guides`, `loupe-outer`, `loupe-inner`, `share-separator`, `desktop-background`, `bell-flash`.

## Default wallpaper and capture settings
- `wallpaper`: `path` image or directory|`@default` (solid); `mode` fill|fit|stretch|center|tile|solid; `color` `#rrggbb`; `interval` positive duration|`@default` (no rotation); `order` random|sorted; `transition` none|fade|slide|wipe; `duration` 600ms.
- `screenshare`: `direct` ask|allow|deny|`@default` (ask); `max-fps` 15..240|auto; `resize` fit|resize; `stream-size` auto|native|half|1080p; `border`, `hide-notifications` yes|no; `remember` ask|never; `keepalive` off|duration. `exclude { }` takes exactly one of `app-id`, `title`, `layer` (case-sensitive, `*` at either end) and `mode` mask|blur (blur for `app-id`); `exclude password-managers|notifications { }` are presets.

## Validation and reload
- `wm --check-config [file]` (`--check`): 0/1, no startup/writes. Report all errors with file/line/column, offending source and suggested fix.
- Reload valid saves/replacements without polling; keep layouts by name, fallback if removed. Invalid startup: embedded defaults. Invalid reload: keep config, show notice until fixed.
- Missing configured command: report setting/program/config path. Missing built-in launcher: silent.

## Key files
- One lenient scanner for `.desktop`, `mimeapps.list` associations, icon-theme `index.theme`: `[Group]`, `key=value` split at first `=`, trim keys/values, accept CRLF. Skip blanks, `#` comments, unterminated headers, lines without `=`; never error.
