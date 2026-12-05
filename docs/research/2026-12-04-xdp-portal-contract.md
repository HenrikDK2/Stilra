# xdg-desktop-portal 1.22.1: what the wm portal relies on

Source read at tag 1.22.1 (`src/`), 2026-12-04. Used by `packages/portals/wm/wm-portal` (slice S9).

## App id of host apps (scopes)

- `xdp-app-info-host.c`: `sd_pid_get_user_unit(pid)`; unit must start with `app-`, then regex `^app-(?:[[:alnum:]]+\-)?(.+?)(?:\-[[:alnum:]]*)(?:\.scope|\.slice)$` (services: `@random` or `-autostart` suffix), then `cunescape`.
- Then `<id>.desktop` must load (`g_desktop_app_info_new`), else app id `""`.
- No dot requirement: `xdp_is_valid_app_id` (needs a dot) is only called for Flatpak ids. `discord` works when `discord.desktop` exists.
- Launcher group is optional and greedy: `app-foo-bar-1.scope` gives `bar`. Always write the launcher (`app-wm-...`) and escape `-` in the id (`\x2d`): `app-wm-foo\x2dbar-1.scope` gives `foo-bar`.
- Needs a frontend built with libsystemd (NixOS: yes); without it every host app id is `""`.

## ScreenCast

- impl ScreenCast has no OpenPipeWireRemote: the frontend opens the PipeWire remote itself with the stream node ids (`screen-cast.c` 999-1088). The backend passes no fds over D-Bus.
- CreateSession and Start get empty options; SelectSources forwards `types`, `multiple`, `cursor_mode`, `persist_mode`, `restore_data`. Requested persist_mode defaults to 0.
- Start results: `streams` required (`id` u, `size` (ii), `pipewire-serial` t read), `persist_mode` = MIN(requested, backend), `restore_data` `(suv)` only when persist_mode > 0. Response != 0 closes the session.
- impl calls use timeout `G_MAXINT`: Start may reply late.
- Persistent tokens: PermissionStore table `screencast`, entry id = token, permissions `{app_id: ["yes"]}`, data = variant of restore_data. Transient tokens live in frontend memory per sender. Empty app id is not refused by the frontend (all id-less apps would share key `""`); the wm portal refuses it.
- Request.Close and Session.Close are synchronous calls from the frontend; the backend's `Closed` signal closes the client session without a Close back.
- Session impl proxy is created at the session path before CreateSession (GetAll there may fail harmlessly).
- Properties cached at frontend start: the backend name must be owned or activatable then (`--ensure` service file).

## Config

- `XDG_CURRENT_DESKTOP` lowercased, `:`-split: `wm` reads `wm-portals.conf` (`[preferred]`, interface key first, then `default`). `.portal` needs `DBusName` and `Interfaces`; `UseIn` optional.
- Screenshot needs an Access backend (kde provides it).
