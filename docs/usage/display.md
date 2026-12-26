# Display and appearance

## Outputs

[Configure monitors](monitors.md) together or individually. EDID supports 1024×768@70Hz.
Connectors identify serial-less displays. [Greeter handoff](display-handoff.md) preserves the picture through login.

Per-output settings include refresh, VRR, HDR and color. Additional monitors try lower refresh, then resolution when GPU-limited. Otherwise a banner explains blank screens.

Closing the lid disables the laptop display with external monitors connected.

## Scale

[Configure](configuration.md) fractional scale.

```conf
output {
    scale = 1.25
}
```

`xwayland-scale` selects native or upscaled X11 rendering.
Bilinear filtering preserves transformed 1/256-pixel crops. Fractional crops use software, sometimes copying GPU buffers.

## HDR

HDR needs display, GPU and driver support, else SDR. [Inspect or change HDR](cli.md#desktop-commands).
[Verify HDR and scanout on hardware](../development/testing.md).
Auto HDR ignores covered content and respects cooldowns. scRGB preserves highlights.

Configure per-output brightness, night color, HDR reference white and ICC profiles. Untinted night light costs nothing.
HDR white changes reuse calibration until configuration reload or output change.
Driver `GAMMA_LUT` accelerates SDR brightness and night color. GPU ICC correction prefers relative tables.
Pipelines cache in `$XDG_CACHE_HOME/stilra/`. Wayland supports color descriptions.

## Appearance

`animations` controls transitions (`off` disables). Reduced motion applies. The [panel](panel.md) blurs live content and fades during login/lock.

Files, Properties and Task Manager blur visible content (28px, 7% visibility). Opaque windows hide wallpaper. Separate menus use `popover`. Embedded menus stay opaque.

`theme` sets positive/error colors and `glass` (default `#14161ced`). Opaque tints, unsupported blur or `frost = off` yield solid backgrounds. Apps can override opacity, blur and frost. Files supports `translucent = no`.

`wallpaper` supports fill, fit, center and tile. Slideshows choose alternatives uniformly at random. Unreadable images use placeholders or solids. Without viewports, solids use shared memory.
[Panel fonts](configuration.md#defaults) have limited complex shaping.

The viewer supports TIFF orientation and both PBM encodings.
Restart GTK after portal updates for grayscale smoothing.

## Renderer selection and recovery

[CLI](cli.md#renderer-selection-and-recovery)

Hidden windows update only for capture/previews. Uploaded scaled surfaces release CPU pixels.
KMS queues content before callbacks. Repaint lead starts at 1ms, grows after compose/GPU overruns, then decays. Shared-memory buffers import where supported, else copy.
[Gauge format](../reference/trace.md).
