# Display

## Outputs

Configure displays in an `output` block, or use a named block such as `output DP-1`. Live hardware currently supports one connected display; multiple virtual outputs are available for tests.

## Scale

Fractional scaling keeps windows and controls at a comfortable size:

```conf
output {
    scale = 1.25
}
```

X11 apps use XWayland. Its `xwayland-scale` setting offers native rendering or upscaling for apps that need it.

## HDR

HDR depends on the display, GPU and driver. Unsupported configurations fall back to SDR. Physical HDR output still needs [hardware verification](../testing/hardware-test.md).

```sh
stilra hdr status
stilra hdr auto
```

`auto` switches for visible HDR content. `on` and `off` select a mode explicitly; add `--persist` to save a change. See [CLI usage](../cli.md).

## Color management

Output settings include brightness, night color, HDR reference white and optional ICC profiles. Use `wm --default-config` for available options. Color-aware Wayland apps can supply their own color descriptions.

## Presentation feedback

Stilra schedules updates around display presentation. Hidden windows normally stop receiving frame updates; active captures and previews keep updating as needed.

## Linux DMA-BUF

Compatible apps can share GPU buffers with the compositor. Available formats and acceleration depend on the driver; unsupported paths fall back when possible.

## SHM buffers

Apps can also submit shared-memory buffers. Stilra uses direct imports where supported and copies otherwise. The backend handles this automatically.
