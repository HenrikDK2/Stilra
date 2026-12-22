# Display and appearance

## Outputs

Configure all outputs or one: [monitors](monitors.md). EDID supports 1024×768@70Hz.
Connectors identify serial-less displays.
See [greeter handoff](display-handoff.md).

## Scale

Set fractional scale in [configuration](configuration.md):

```conf
output {
    scale = 1.25
}
```

`xwayland-scale` chooses native rendering or upscaling for X11 apps.

Bilinear filtering preserves 1/256-pixel crops across transforms. Fractional crops use software, sometimes copying GPU buffers.

## HDR

HDR needs display, GPU and driver support, else SDR.
Verify HDR and scanout [on hardware](../development/testing.md).
[Inspect or change HDR](cli.md#desktop-commands).
Auto HDR ignores covered content and respects switch cooldowns.

## Color management

Configure brightness, night color, HDR reference white and ICC profiles per output. Untinted night light costs nothing. Framebuffer-copy displays (virtio, USB) receive damage clips. GPU pipelines cache in `$XDG_CACHE_HOME/stilra/`.
HDR white adjustments reuse ICC calibration until configuration reload or output change.
With a driver `GAMMA_LUT`, SDR brightness and night color run on display hardware; ICC profiles use the GPU.
Wayland supports color descriptions.

## Animations

`animations` controls transitions (`off` disables them). Reduced motion applies. The panel fades during login and lock.

## Appearance

Files, Properties and Task Manager blur visible content (28 px, 7% visibility). Opaque windows hide wallpaper. The [panel](panel.md) blurs live content. Separate menus use `popover`. Embedded menus stay opaque.

`theme` sets positive and error colors and `glass` (default `#14161ced`). Opaque tints, unsupported blur or `frost = off` give solid backgrounds. Apps can override opacity, blur and frost. Files supports `translucent = no`.

`wallpaper` supports fill, fit, center and tile. Random slideshows choose uniformly among alternatives. Unreadable images use placeholders or solid colors. Without viewports, solids use shared memory. Panel [settings](configuration.md#defaults) control fonts. Complex shaping remains limited.

The viewer honors TIFF orientation and reads both PBM encodings. SVG clips follow references. Opacity groups fill and stroke. Font searches recheck mutable files and prefer earlier directories.

Restart GTK after portal updates for grayscale smoothing.

## Renderer selection and recovery

See [CLI options and recovery](cli.md#renderer-selection-and-recovery).

## Updates and app buffers

Hidden windows update only for capture or previews. Uploaded scaled surfaces release CPU pixels.
KMS sends callbacks after queuing content. Repaint lead starts at 1 ms, grows after compose/GPU overruns, then decays. Modesets clear staged planes. DPMS wakes honor `link-status`. Idle flips trim staging and heap. Flips count toward wakeups.
Vulkan ([loader-free startup priority](cli.md#renderer-selection-and-recovery)) samples GPU buffers, converting HDR, ten-bit; early open logs `loader`.
Shared-memory buffers import where supported, else copy.
Gauges: [trace format](../reference/trace.md).
