# Screen sharing

The portal picker groups live previews under Screens, Windows and Region. A colored outline marks the selected card. The options pane shows source details and sharing controls. The Share button confirms the selection.

![Screens tab and display card in the headless portal picker](screens.png)

## Capture controls

- Region mode dims the area outside the selection. The minimum region is 64 × 64 logical pixels. A crop can be pinned to a window.
- Direct capture consent shows the requesting process and offers Deny or a per-request, per-session or persistent grant. Deny starts focused.
- During sharing, a colored ring marks the source and a LIVE chip opens Sessions. Stop individual sessions or all sessions there. Saved permissions lists grants with a Revoke action.
- Portal Screenshot can open its own source picker. PickColor opens a magnifying loupe with a hex readout. See [screenshot behavior](../../behavior.md#screenshots) for the separate desktop editor.

![LIVE chip and the edge of the capture ring](sharing.png)

## Configuration

`screenshare { }` in the shared config:
```
screenshare {
    direct             = ask    # ask | allow | deny
    max-fps            = auto   # auto | 15..240
    resize             = fit    # fit | resize
    stream-size        = auto   # auto | native | half | 1080p
    border             = yes
    hide-notifications = yes
    remember           = ask    # ask | never
    keepalive          = off    # off | <duration>
    exclude password-managers { }
    exclude notifications { }
    exclude {
        app-id = org.keepassxc.*
        mode   = blur
    }
    exclude {
        title = *Private Browsing*
    }
}
```
- Unknown `screenshare` settings are ignored. Reload sends the settings to the portal (`config` event) and new streams and negotiations use them. wm applies `stream-size`, `keepalive`, `hide-notifications` and `border`; the portal applies `max-fps`, `resize` and `remember`. `border = yes` is the default and reload applies it to existing shares.
- `direct`: policy for ext-image-copy-capture and wlr-screencopy clients. Default `ask`.
- `max-fps`: upper frame rate for every stream. `auto`: no user cap.
- `resize`: default window stream size mode. `fit`: fixed stream size, content scaled down and letterboxed. `resize`: stream follows the window up to its pool maximum.
- `stream-size`: default size of output, region and ultrawide streams. `auto`: `half` for sources wider than 3840 buffer px, else `native`. `1080p`: fit inside 1920x1080. Downscaling is a box filter in wm.
- `hide-notifications`: while any LIVE capture session exists, wm hides surfaces in the `notifications` layer namespace and panel pauses toast display and expiry. After the last session ends, still-open panel toasts return with their remaining display time. Reload applies this setting immediately.
- `remember`: `never` hides the picker's Remember control; persist_mode is always 0.
- `keepalive`: the portal resends the last buffer after this long without a frame. Default `off`.
- `exclude [preset] { }`: any number. Exactly one match key: `app-id`, `title` or `layer` (layer-shell namespace); `*` at either end; case-sensitive. Double quotes around the value are dropped and keep a `#` in it from starting a comment. `mode = mask` (default, solid fill) or `blur` (cosmetic frost; `app-id` rules only, else an error). Presets take no match key and only `mode = mask`: `password-managers` (app ids `org.keepassxc.KeePassXC`, `com.bitwarden.desktop`, `Bitwarden`, `1Password`, `org.gnome.World.Secrets`), `notifications` (layer namespace `notifications` and panel toasts). The rule name shown in the picker is the preset name or the match value.

## Capture behavior

The picker shows outputs by name and windows from every workspace. Each output preview follows its display orientation. Fit holds the stream size when a window resizes, while Resize follows the window up to the pool limit. Cursor display follows the portal request and the picker can hide it.

Private mode, a closed source and pause show placeholder frames. Their precedence is private, closed, then paused. Exclusions apply to streams, thumbnails and screenshots. See [screen sharing behavior](../../behavior.md#screen-sharing).

### Restore data

A persistent grant saves a source and its options under the requesting app's identity. The portal returns restore data as `("wm", 2, v)` with a `grant` ID and an optional `label`. A later request can skip the picker when that app presents a valid grant ID. Revoking the grant removes that shortcut.
