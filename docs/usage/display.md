# Display and appearance

## Outputs

Hardware supports one connected display. Use `output` for all displays or `output DP-1` for one.

## Scale

Set fractional scale in [configuration](configuration.md):

```conf
output {
    scale = 1.25
}
```

`xwayland-scale` chooses native rendering or upscaling for X11 apps.

## HDR

HDR depends on the display, GPU and driver; unsupported setups fall back to SDR.
Physical HDR and direct scanout still need [hardware testing](../development/testing.md).
Use [HDR commands](cli.md#desktop-commands) to inspect or change modes.
An HDR change that fails during preparation reports the error and keeps the
existing display session and input resources.

## Color management

Output settings include brightness, night color, HDR reference white and optional
ICC profiles. Color-aware Wayland apps can supply color descriptions.

## Animations

The `animations` block controls transition speed and duration; `animations = off`
disables them. Reduced-motion settings are respected.

## Appearance

Opacity, blur and frost support per-app overrides. Positive and error text follow `theme`.

Files, Properties and Task Manager use one 90% opaque popover tint
(default `#14161ce6`) over 28 px blur. In `theme`, `glass` overrides it.
Opaque tints, `frost = off` or unsupported blur produce solid backgrounds.
In `files`, `translucent = no` disables glass for Files and Properties.

`wallpaper` supports images, slideshows, fill, fit, center and tile.
Unreadable PNG, JPEG or WebP images use placeholders or solid colors.
Panel [settings](configuration.md#defaults) control fonts. Complex shaping remains limited.

Restart GTK apps after portal updates for grayscale smoothing and slight hinting at fractional scales.

## Renderer selection and recovery

Stilra uses Vulkan: DRM/KMS for the desktop, memory rendering for headless tests.
Desktop sessions default to a GPU; headless sessions use Mesa lavapipe.
`wm --renderer software` selects slower software rendering for diagnosis.

After GPU failure, Stilra attempts lavapipe recovery. Nix packages include it;
without it, rendering cannot continue.
Renderer replacement retries unchanged GPU buffers. Failed completion uses source
restoration or repaint requests for texture-only images.

## Updates and app buffers

Hidden windows normally stop receiving frames; captures and previews keep updating
as needed. GPU-buffer support depends on drivers. Shared-memory buffers use direct
imports where supported and copies otherwise; fallback is automatic where possible.
