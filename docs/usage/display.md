# Display and appearance

## Outputs

Configure `output` globally or per display (`output DP-1`). EDID supports 1024×768@70Hz.
Connectors distinguish displays without serials.
See [greeter handoff](display-handoff.md).

## Scale

Set fractional scale in [configuration](configuration.md):

```conf
output {
    scale = 1.25
}
```

`xwayland-scale` chooses native rendering or upscaling for X11 apps.

Viewport crops preserve 1/256-pixel edges through bilinear sampling, including flipped quarter turns. Fractional source edges use the software transform path and can cost an extra copy of readable GPU buffers.

## HDR

HDR needs display, GPU and driver support, else SDR.
Physical HDR and scanout need [hardware testing](../development/testing.md).
[HDR commands](cli.md#desktop-commands) inspect or change modes.
Auto HDR ignores covered content and respects switch cooldowns.

## Color management

Outputs support brightness, night color, HDR reference white and ICC profiles. A configured night light costs nothing while it shows no tint. Damage clips go to displays that copy the framebuffer (virtio, USB); the GPU pipeline cache lives in `$XDG_CACHE_HOME/stilra/`.
With a driver `GAMMA_LUT`, SDR brightness and night color run on display hardware; ICC profiles use the GPU.
Wayland apps can supply color descriptions.

## Animations

`animations` sets transition speed and duration (`off` disables them); reduced motion is respected. The panel fades with login/lock transitions.

## Appearance

Files, Properties and Task Manager blur the visible scene (28 px smooth blur, 7% visibility). Opaque windows hide wallpaper. The [panel](panel.md) blurs live content. Separate Files and panel menus use `popover`; embedded menus stay opaque.

`theme` `glass` overrides the 93% window tint (default `#14161ced`). Opaque tints, `frost = off` or unsupported blur give solid backgrounds. Positive and error text follow `theme`. Per-app rules override opacity, blur and frost. Whole-window blur/frost samples live content. In `files`, `translucent = no` disables glass.

`wallpaper` supports images, slideshows, fill, fit, center and tile. Unreadable PNG/JPEG/WebP files use placeholders or solid colors. Without viewport support, solid colors use shared memory. Panel [settings](configuration.md#defaults) control fonts. Complex shaping remains limited. Random slideshows give every picture except the last one equal odds when alternatives exist.

The image viewer reads plain and packed PBM bitmaps and applies TIFF orientation before fitting images.
SVG clips follow referenced shapes and their offsets. A shape’s opacity applies once across its fill and stroke. Equal style matches prefer earlier font directories, and the font index rechecks mutable files on startup.

Restart GTK apps after portal updates for grayscale smoothing at fractional scales.

## Renderer selection and recovery

Renderer options, profiles and GPU recovery are in [CLI](cli.md#renderer-selection-and-recovery).

## Updates and app buffers

Hidden windows receive frames only for captures, previews; uploaded scaled surfaces drop parked CPU pixels.
KMS sends frame callbacks once a flip queues content; repaint lead floor: 1 ms, modesets clear staged planes, and DPMS wakes honor `link-status`. Late flips widen lead only for compose/GPU overrun, then decay. Idle flips trim staging and heap; flip events count as wakeup work.
Vulkan ([loader-free startup priority](cli.md#renderer-selection-and-recovery)) samples GPU buffers, converting HDR, ten-bit; early open logs `loader`.
Shared-memory buffers import where supported, else copy.
Gauges: [trace format](../reference/trace.md).
