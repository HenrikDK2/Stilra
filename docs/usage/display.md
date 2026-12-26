# Display and appearance

## Outputs

[Configure monitors](monitors.md) together or individually. EDID supports 1024×768@70Hz.
Connectors identify serial-less displays.
[Greeter handoff](display-handoff.md) keeps the picture through login.

Each monitor controls refresh rate, HDR, variable refresh and color profile independently. When a new display exceeds GPU capacity, Stilra lowers its refresh rate, then resolution, then disables it with an explanatory banner.

Targeted HDR preserves other monitors’ runtime white. `--persist` reports save failures without reverting live changes.

Closing the lid disables the laptop screen with another display.

## Scale

[Configure](configuration.md) fractional scale.

```conf
output {
    scale = 1.25
}
```

`xwayland-scale` selects native or upscaled X11 rendering.

Bilinear filtering preserves 1/256-pixel crops and rounds pixel values once across transforms. Fractional crops use software, sometimes copying GPU buffers.

## HDR

HDR needs display, GPU and driver support, else SDR.
Verify HDR and scanout [on hardware](../development/testing.md).
[Inspect or change HDR](cli.md#desktop-commands).
Auto HDR ignores covered content and respects switch cooldowns. scRGB preserves highlights.

## Color management

Configure brightness, night color, HDR reference white and ICC profiles per output. Untinted night light costs nothing. GPU pipelines cache in `$XDG_CACHE_HOME/stilra/`.
HDR white adjustments reuse ICC calibration until reload or output change.
Driver `GAMMA_LUT` runs SDR brightness and night color on display hardware. ICC profiles use the GPU, preferring relative-intent tables.
Wayland supports color descriptions.

## Animations

`animations` controls transitions (`off` disables them). Reduced motion applies. The panel fades during login and lock.

## Appearance

Files, Properties and Task Manager blur visible content (28 px, 7% visibility). Opaque windows hide wallpaper. The [panel](panel.md) blurs live content. Separate menus use `popover`. Embedded menus stay opaque.

`theme` sets positive and error colors and `glass` (default `#14161ced`). Opaque tints, unsupported blur or `frost = off` give solid backgrounds. Apps can override opacity, blur and frost. Files supports `translucent = no`.

`wallpaper` supports fill, fit, center and tile. Random slideshows choose uniformly among alternatives. Transitions start from the displayed pixels. Unreadable images use placeholders or solid colors. Without viewports, solids use shared memory. Panel [settings](configuration.md#defaults) control fonts. Complex shaping remains limited.

The image viewer honors TIFF orientation and reads both PBM encodings.

Restart GTK after portal updates for grayscale smoothing.

## Renderer selection and recovery

See [CLI options and recovery](cli.md#renderer-selection-and-recovery).

## Updates and app buffers

Hidden windows update only for capture or previews. Uploaded scaled surfaces release CPU pixels.
KMS sends callbacks after queuing content. Repaint lead starts at 1 ms, grows after compose/GPU overruns, then decays. Shared-memory buffers import where supported, else copy.
Gauges: [trace format](../reference/trace.md).
