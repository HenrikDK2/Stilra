# Display and appearance

## Outputs

Stilra supports one display. Configure `output` globally or per display (`output DP-1`).
See [greeter handoff](display-handoff.md).

## Scale

Set fractional scale in [configuration](configuration.md):

```conf
output {
    scale = 1.25
}
```

`xwayland-scale` chooses native rendering or upscaling for X11 apps.

## HDR

HDR requires display, GPU and driver support. Otherwise Stilra uses SDR.
Physical HDR and direct scanout still need [hardware testing](../development/testing.md).
Use [HDR commands](cli.md#desktop-commands) to inspect or change modes.
Failed HDR preparation reports errors and preserves session and input resources.

## Color management

Outputs support brightness, night color, HDR reference white and ICC profiles.
Wayland apps can supply color descriptions.

## Animations

Set transition speed and duration in `animations` or use `animations = off`.
Stilra respects reduced motion.

## Appearance

Files, Properties and Task Manager sample only the wallpaper (28 px smooth blur,
7% visibility). Without wallpaper, they use the desktop color.
The [panel](panel.md) blurs live content. Separate Files and panel menus
use the `popover` tint. Embedded menus stay opaque.

In `theme`, `glass` overrides the 93% opaque window tint
(popover color, default `#14161ced`).
Opaque tints, `frost = off` or unsupported blur give solid backgrounds.
Positive and error text follow `theme`.
Per-app rules override opacity, blur and frost. Whole-window blur
or frost samples live content.
In `files`, `translucent = no` disables glass for Files and Properties.

`wallpaper` supports images, slideshows, fill, fit, center and tile.
Unreadable PNG, JPEG or WebP images use placeholders or solid colors.
Panel [settings](configuration.md#defaults) control fonts. Complex shaping remains limited.

Restart GTK apps after portal updates for grayscale smoothing and slight hinting at fractional scales.

## Renderer selection and recovery

Vulkan uses DRM/KMS on desktop GPUs and Mesa lavapipe in memory for headless tests.
`wm --renderer software` selects slower software rendering for diagnosis.

GPU recovery requires lavapipe, included in Nix packages.
Renderer replacement retries unchanged GPU buffers. Failed completion uses source
restoration or repaint requests for texture-only images.

## Updates and app buffers

Hidden windows normally stop receiving frames except for captures and previews.
GPU buffers depend on driver support. Shared-memory buffers use direct imports
where supported and copy automatically otherwise.
