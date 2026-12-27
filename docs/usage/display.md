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

Unsupported displays/GPUs/drivers use SDR. [Verify HDR](../development/testing.md); [HDR CLI](cli.md#desktop-commands).
Auto HDR ignores covered content, respects cooldowns. scRGB keeps highlights.
Previews/captures keep native HDR; SDR shadows/screenshots follow output white; peak clipping needs composition. Vulkan provides a 10-bpc Gamma 2.2 `hdr_scene` (`A2B10G10R10`) pass with PQ scanout and on-demand SDR capture.

## Color management

Shared `output` sets brightness, night color, HDR white and ICC. White persists per monitor. Untinted night light is free. Pipelines cache in `$XDG_CACHE_HOME/stilra/`.
HDR white reuses ICC calibration until reload/output change.
`GAMMA_LUT` handles SDR brightness/night color. ICC uses the GPU (relative intent).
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

Hidden windows refresh for captures/previews only. Scaled uploads free CPU pixels. Resizing repeats cropped/video edges.
KMS callbacks follow queuing. Repaint lead starts at 1 ms, grows on compose/GPU overruns, then decays. SHM buffers import if supported, else copy.
Gauges: [trace format](../reference/trace.md).
