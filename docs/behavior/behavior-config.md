# Config

## Sources and precedence
- Read `--config FILE` or `$XDG_CONFIG_HOME/stilra/config` (default `~/.config/stilra/config`). Missing explicit path is an error; missing default path installs embedded defaults atomically, or uses them in memory. `STILRA_DEFAULT_CONFIG` can supply a system file when user config is absent.
- Home Manager precedence: `config.managed`, existing user choices in `config`, then `config.local`. Unchanged old generated defaults inherit managed values. Explicit `--config` selects that file alone. Settings controls write changed keys to the local overlay; preserve unrelated text and managed sources. Restart when enabling/removing management or switching from system fallback to newly created user file.
- Seed user writes from system defaults; explicit custom files are edited in place. Components may install missing blocks atomically when writable. Greeter uses selected account's managed precedence, 1 MiB read cap and home-relative wallpaper.
- `wm --default-config` prints defaults; `@default` delegates to backend/base palette where supported.

## Syntax
`name = value`; `name [label] { ... }`; one setting per line. `#` starts comments outside quotes and color literals. Unknown names are errors unless documented otherwise.

## Top-level settings
- `panel`, `wallpaper`, `window`, `theme`, `animations`, `idle`, `screenshare`, `files`, `image-viewer`, `input NAME`, `gestures`: see component behavior. Component-owned keys may warn or be ignored by wm.
- `terminal`, `launcher`, `bell`: argv commands without shell. Terminal/launcher precedence is CLI, environment, config, built-in. Default terminal Alacritty then Foot; launcher Seek when installed. `bell-flash = off` by default.
- `focus-follows-mouse`, `workspace-swipe`, `keyboard-layouts`, `keyboard-keymap`, `allow-tearing`, `nested-host-key` (Right Ctrl): see input and display behavior.
- `focus-indicator = context|always|off` (default context; `@default` is context) and `focus-indicator-style = outline|handle`: see [windowing](behavior-windowing.md#focus-indicator). Reload applies live.
- `profile-auto-dump = on|off` (default on); active recordings dump after three misses in 1 s or a frame over four refresh periods; one dump per 5 min, retain 20.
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

## Validation and reload
- `wm --check-config [file]` (`--check`): 0/1, no startup/writes. Report all errors with file/line/column, offending source and suggested fix.
- Reload valid saves/replacements without polling; retain layouts by name, fall back if removed. Invalid startup uses embedded defaults; invalid reload retains config and shows notice until corrected.
- Missing configured commands identify setting, program and config path; unavailable built-in launcher is silent.
