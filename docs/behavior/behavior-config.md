# Configuration

## Sources and precedence

- Read `--config FILE` or `$XDG_CONFIG_HOME/stilra/config` (default `~/.config/stilra/config`). Missing explicit file: error. Missing default: atomically install embedded defaults or use in memory; `STILRA_DEFAULT_CONFIG` supplies a system file if user config is absent.
- Home Manager precedence (lowest first): `config.managed`, user choices in `config`, `config.local`. Unchanged old generated defaults inherit managed values. `--config` reads only that file. Settings write changed keys to local overlay, preserving other text/sources. Restart on management change or system fallback → new user file.
- Seed writes from system defaults; edit explicit custom files in place. Add missing component blocks atomically if writable. Greeter: selected account's managed precedence, 1 MiB read cap, home-relative wallpaper.
- `wm --default-config` prints defaults; see [default value conventions](#default-value-conventions).

## Syntax

`name = value`; `name [label] { ... }`; one setting per line. `#` starts comments outside quotes and color literals. Reject unknown names unless documented; ignore removed top-level keys (`nested-host-key`) for old configs. Errors show file/line, expected kind, spelling tip; `config.managed` errors point to source Nix settings.


Edit existing settings or blocks, for example:

```conf
terminal = foot
gaps {
    inner = 6
    outer = 6
}
output {
    scale = 1.25
}
panel {
    clock = 24h
}
wallpaper {
    path = ~/Pictures/wallpaper.png
    mode = fill
}
theme {
    accent = #3465a4
}
```

Install Foot and choose an existing wallpaper. `output` supplies defaults; `output DP-1` overrides that display. For managed settings, edit [Home Manager configuration](../nix/nix-setup.md).

## Top-level settings

- `panel`, `wallpaper`, `window`, `theme`, `animations`, `idle`, `screenshare`, `files`, `image-viewer`, `input NAME`, `gestures`: see component behavior. wm may warn or ignore component keys.
- `terminal`, `launcher`, `bell`: argv, no shell. Terminal/launcher: CLI > env > config > built-in. Default Alacritty then Foot; Seek if installed. `bell-flash = off` default.
- `focus-follows-mouse`: [desktop](behavior-intro.md#behavior); `workspace-swipe`, `keyboard-layouts`, `keyboard-keymap`: [input](behavior-input.md#input-devices); `allow-tearing`: [display](behavior-display.md#tearing-control).
- `focus-indicator` and `focus-indicator-style`: [values and behavior](behavior-windowing.md#focus-indicator) (`@default` indicator = context). Live reload.
- `profile-auto-dump = on|off` (default on); active recordings dump after three misses in 1 s or a frame over four refresh periods; one dump per 5 min, retain 20.
- `report`: [issue reports](behavior-diagnostics.md#issue-report).
- `profile toggle` (alias `profile-dump`): [recording shortcut](behavior-input.md#keybindings).
- `profile-session-max = MiB` (default 2048, 16–1048576): disk cap for `STILRA_PROFILE=1` in `~/.local/state/stilra/profiles/session-<boot>-<pid>/`; prune oldest first, mark in report.
- `output { }`: common settings; `output NAME { }`: per-output overrides. See [display](behavior-display.md).
- `gaps { inner, outer }`: nonnegative logical pixels (defaults: inner 8, outer 12), before layout; ignore for fullscreen/floating. Layout-specific gaps override common.
- `layout NAME`, `keybinds`, `app ID` and `app tag:NAME` define layout, shortcut and application policy.

## Layout rules

- `columns`: normalized percentages or weights; `fill`: opening column order (ordinal/index or left/middle/right); `extra`: further windows; `empty = collapse|keep` (default collapse).
- Even stacks per column. Workspaces remember layout; explicit layouts replace built-ins, first is default.
- Auto default aspect ≥3: centered (25/50/25, master middle, alternate right/left); else master-stack (one full area, then left master/right stack). Keep manual selections/reservations across layout changes.

## Keybinding rules

- `<combo> = <action>` overrides [default bindings](behavior-input.md#keybindings); `none` removes. Modifiers `Mod`, `Super`, `Alt`, `Ctrl`, `Shift`; US key name, XF86 name or evdev `code<N>`.
- Actions: `terminal`, `launcher`, `spawn <command>`, `focus|move left|right|up|down`, `fullscreen`, `float`, `layout next|prev`, `keyboard-layout next`, `panel clock|status`, `workspace|send 1..10`, `workspace overview`, `close`, `exit`, `share private|stop`, `screenshot region|output`, `none`. Spawn resolves program on load and runs argv without shell.

## Application rules

- Case-sensitive match: app ID, X11 class or `tag:NAME`, wildcard at either end. Tags apply to placement and effects, not key forwarding or autostart.
- `floating`, `opacity`, `blur`, `frost`, border colors set window policy. `workspace = 1..10`; `silent = yes` prevents workspace/focus switch and activation token.
- `tile-slot = 1..32` needs explicit workspace. First matching tiled window claims free reservation; never wait for earlier slots. Minimize/float retain; unmap, move drag/send release. Preserve order, swaps/manual drops; release removed reservations on reload.
- `start = <command> [flags...]`, `delay = <duration>` (ms/s/m): quoted argv, no shell. Equal deadlines use config order. Reload starts new pairs once, cancels removed pending starts, keeps running apps.
- `global-keys` forwards to unfocused apps unless wm binding wins; `exclusive-keys` wins over wm and focused client. Releases follow press recipients and unmap clears held keys.
- Thumb buttons normally stay pointer events in every app, including Discord. The [Nix keyboardOnlyRecorders option](../nix/nix-setup.md#global-shortcuts) sets `side-button-keys = yes` per listed app. This translates them to F13/F14 for a focused native keyboard-only app under the pointer. The last matching setting wins. Translation never reaches global listeners and is disabled during lock, inhibition or drags. A bound global button takes precedence.
- To migrate, remove any explicit translation rule and re-record the physical button in [Global shortcuts](behavior-capture.md#global-shortcuts). Only an explicit recorder grant treats F13/F14 as the corresponding mouse button for that action.
- `panel-control = allow|deny` (default deny) allows `wm_panel_v1` requests from matching unsandboxed clients. Otherwise only the wm-launched panel can act.
- `virtual-input = allow|deny` defaults to deny. Allow an accessibility client to send virtual keyboard and headless pointer input outside the greeter and session lock. Reconnect after adding the rule. Removing it also stops existing devices.
- `input-method = allow|deny` defaults to deny. Allow an input method to register for enabled text fields. Also allow virtual input if the method uses a virtual keyboard.
- `clipboard-control = allow|deny` defaults to deny. Allow a clipboard manager to read or replace clipboard and primary selections without focus. Reconnect after adding the rule. Removing it also stops existing devices.
- When app blocks overlap for one executable, an explicit deny overrides an allow for the same permission. A direct capture prompt takes precedence over an allow. Restrictions also follow executable symlinks.
- For executable allow rules, use an absolute executable path or a basename resolving to one trusted installation on the compositor PATH. Grants require a live peer and matching path, device, inode and change time. Replacing the binary invalidates existing pins. Remove and re-add the rule to approve the replacement. Legacy path-only saved capture grants require fresh consent.
- `share-direct = ask|allow|deny` matches executable name or absolute path and precedes saved approval and global direct policy. Reject non-UTF-8 paths; don't save approvals with newlines. `share-dmabuf = yes` permits portal DmaBuf for the app (default MemFd only).

## Default config reference

Print the complete defaults with `wm --default-config`; the groups below describe accepted values. Source: [default.conf](../../packages/wm/wm-core/src/config/default.conf).

## Default value conventions

Generated file: real defaults only. `@default` means unset; unset uses built-in/backend/base palette where supported. Durations: `30s`, `4m`, `150ms`.

## Default general and input settings

- Top level: `allow-tearing`, `wallpaper` on|off; `focus-follows-mouse` yes|no; `workspace-swipe` yes|no|`@default` (yes); `bell` argv|`@default` (silent); `bell-flash` on|off|`@default` (off); `keyboard-layouts` comma-separated XKB names|`@default` (`XKB_DEFAULT_LAYOUT`); `keyboard-keymap` path|`@default` (compile layouts); `panel` on|off|`@default` (start when installed); `terminal`, `launcher` argv.
- `idle`: [defaults and timeouts](behavior-session.md#idle-and-power); stage timeouts positive duration|off.
- `window`: [opacity, blur, frost](behavior-rendering.md#translucency-blur-frost); `tile-drag-key` Shift (either Shift, or a key other than Escape).
- `animations`: [enabled, speed, curves and durations](behavior-rendering.md#animations).
- `app`: see [application rules](#application-rules). `global-keys`, `exclusive-keys`: comma-separated combos; `start`: argv; `delay`: duration; `silent`, `floating`, `share-dmabuf`, `side-button-keys`: yes|no; effects as `window`.
- `input NAME`: [device settings and ranges](behavior-input.md#input-devices).

## Default output settings

- `output`: [scale](behavior-display.md#scale); `xwayland-scale` native|upscale; `xwayland-acceleration` auto|off (auto: Xwayland glamor/DRI3 when a render node exists, one shm retry if it fails to start; off: always `-shm`; applies at next Xwayland start); `peak`, `min` nits|`@default` (backend metadata); `reference-white` 80..1000 nits|auto|`@default` ([resolution](behavior-display.md#hdr-white-and-brightness)); `vividness` 0%..100% (0%); `brightness` 10%..100% (100%); `night-temperature` 1700..6500 K|`@default` (off); `night-from`, `night-to` HH:MM|sunrise|sunset|`@default` (no schedule); `latitude` -90..90, `longitude` -180..180 (sun times); `night-fade` duration|`@default` (30m); `icc` RGB ICC v2/v4 path|`@default`; [`hdr`](behavior-display.md#hdr-signalling-and-capability), [`sdr-gamut`, `hdr-metadata`](behavior-display.md#hdr-output-tuning). Named outputs also accept `enabled` yes|no, `position` X,Y (-65535..65535), `mode` WxH[@HZ], `vrr` off|on|auto, `transform` normal|90|180|270|flipped|flipped-ANGLE.

## Default panel and theme settings

- `panel`: `enabled` yes|no|`@default` (follow top-level `panel`); `font`, `mono` installed family or font path (Inter, Noto Sans Mono); `clock` 12h|24h; `week` iso|none; `dock` space-separated desktop IDs, `""` none, `@default` installed terminal, browser and file manager; `icon-theme` (Papirus-Dark); `tray`, `mic-mute-sound`, `do-not-disturb` yes|no; `tray-hidden`, `tray-order` space-separated item IDs.
- `theme`: `frost` on|off (off uses opaque fills). Colors are `#rrggbb`, `#rrggbbaa` or `@default`: `accent`, `accent-ink`, `accent-text`, `accent-soft`, `text-1`..`text-3`, `glass`, `popover`, `card`, `hover`, `separator`, `border`, `highlight`, `shadow`, `focus`, `ws-empty`, `ws-occupied`, `ws-active`, `toggle-off`, `slider-track`, `badge`, `danger`, `rec`, `on-rec`, `success`, `outline-active` (follows accent), `outline-inactive`, `tile-preview` (follows glass), `banner-text`, `banner-muted`, `banner-accent`, `banner-background`, `lock-background`, `greeter-background`, `lock-scrim`, `overlay-scrim`, `region-scrim`, `region-guides`, `loupe-outer`, `loupe-inner`, `share-separator`, `desktop-background`, `bell-flash`.

## Default wallpaper and capture settings

- `wallpaper`: [path, mode, color, interval, order, transition, duration](behavior-rendering.md#translucency-blur-frost).
- `screenshare`: [direct, max-fps, resize, stream-size, border, hide-notifications, remember, keepalive, exclude](behavior-capture.md#configuration).

## Validation and reload

- `wm --check-config [file]` (`--check`): 0/1, no startup/writes. Report all errors with file/line/column, offending source and suggested fix.
- Reload valid saves/replacements without polling; retain layouts by name, fallback if removed. Invalid startup: embedded defaults. Invalid reload: keep config, notice until fixed.
- Missing configured command: report setting/program/config path. Missing built-in launcher: silent.

## Key files

- One lenient scanner for `.desktop`, `mimeapps.list` associations, icon-theme `index.theme`: `[Group]`, `key=value` split at first `=`, trim keys/values, accept CRLF. Skip blanks, `#` comments, unterminated headers, lines without `=`; never error.
