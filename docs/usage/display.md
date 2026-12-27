# Display and appearance

## Outputs

[Configure monitors](monitors.md) together or individually. EDID supports 1024×768@70Hz.
Connectors identify serial-less displays.
[Greeter handoff](display-handoff.md) keeps the picture through login.

Refresh, HDR and VRR are per-monitor. GPU limits lower refresh, then resolution, before disabling new monitors with an explanatory banner.

Targeted HDR preserves other monitors’ runtime white. `--persist` reports save failures without reverting live changes.

With external monitors, lid closure disables the laptop screen.

## Scale

[Configure](configuration.md) fractional scale.

```conf
output {
    scale = 1.25
}
```

`xwayland-scale` selects native or upscaled X11 rendering. Rounded outlines follow scaling.

Bilinear filtering preserves 1/256-pixel crops, rounding once across transforms. Fractional crops use software, sometimes copying GPU buffers.

## HDR

Unsupported displays, GPUs or drivers use SDR.
[Verify HDR/scanout](../development/testing.md); [HDR CLI](cli.md#desktop-commands).
Auto HDR ignores covered content and respects cooldowns. scRGB preserves highlights.
Window previews/captures keep native HDR; peak clipping needs composition.

## Color management

Shared `output` sets brightness, night color, HDR white and ICC. White persists per monitor. Untinted night light is free. GPU pipelines cache in `$XDG_CACHE_HOME/stilra/`.
HDR white adjustments reuse ICC calibration until reload or output change.
`GAMMA_LUT` handles SDR brightness and night color. ICC profiles use the GPU, preferring relative-intent tables.
Wayland supports color descriptions.

## Animations

`animations` controls transitions (`off` disables them). Reduced motion applies. Panels fade during login and lock.

## Appearance

Files, Properties and Task Manager blur visible content (28 px, 7% visibility). Opaque windows hide wallpaper. The [panel](panel.md) blurs live content. Separate menus use `popover`. Embedded menus stay opaque.

`theme` sets positive and error colors and `glass` (default `#14161ced`). Opaque tints, unsupported blur or `frost = off` give solid backgrounds. Apps can override opacity, blur and frost. Files supports `translucent = no`.

`wallpaper` supports fill, fit, center and tile. [Per-monitor resets](configuration.md#defaults) override shared settings. Random slideshows sample alternatives uniformly. Transitions start from displayed pixels. Unreadable images use placeholders or solid colors. Without viewports, solids use shared memory. Panel [settings](configuration.md#defaults) control fonts. [Layout](../../libs/toolkit/font/src/layout.rs) is left-to-right only.

Image Viewer honors TIFF orientation and both PBM encodings.

Restart GTK after portal updates for grayscale smoothing.

## Renderer selection and recovery

[CLI options and recovery](cli.md#renderer-selection-and-recovery).

## Updates and app buffers

Hidden windows refresh for captures/previews only. Scaled uploads release CPU pixels. Resizing repeats cropped and video edges.
KMS callbacks follow queuing. Repaint lead starts at 1 ms, grows after compose/GPU overruns, then decays. Shared-memory buffers import if supported, else copy.
Gauges: [trace format](../reference/trace.md).
