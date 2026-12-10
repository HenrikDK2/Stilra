# Backends

`--backend headless [--size WxH]` renders to memory with virtual input for tests and benchmarks.

## Renderer selection and recovery
- Every frame composes on Vulkan; there is no CPU compositor. `--renderer vulkan|auto|software`: `auto` (default) tries the GPU on KMS and uses lavapipe (Mesa's CPU Vulkan driver) on headless; `vulkan` tries the GPU everywhere; `software` means lavapipe. A GPU that fails to open falls back to lavapipe with a logged reason and a once-per-session notice on a display. Without lavapipe the compositor fails to start with an error naming the missing driver. `WM_VK_RENDER_NODE` chooses a render node or `0` for lavapipe. Nix packages ship Mesa's lavapipe and the NixOS module enables `hardware.graphics`.
- Preserve equivalent SDR/HDR, effects and capture on GPU and lavapipe. Publish capture only after its fence completes.
- Vulkan loss: log/trace once, release GPU resources, repaint on lavapipe; a lavapipe that cannot open is fatal. Preserve available client pixels (failed imports may be black); continue capture. Retry `--gpu-retry COUNT[:SECONDS]` (default `1:5`; `0` disables); restore supported modifiers and repaint on recovery.
- Headless fault injection: `WM_TEST_DEVICE_LOST=<submit|fence|import|copy>:<file>`; optional `WM_TEST_DEVICE_LOST_EVENTS=<socket>`.

## Scanout planning and test controls
- Use primary, overlay and cursor planes for eligible opaque content, respecting geometry, color, effects, format/modifier, z-order and acquire fences. Compose incompatible content; cache refused plane/format/modifier combinations.
- `--planes default[,overlays=N][,cursor=off|SIZE][,primary=FMT+FMT][,noscale][,tiled]` and `--kms-fake default|reject=PLANE:FOURCC[:MOD],noimport=FOURCC` model KMS capabilities and refusals in headless tests.
- `--scanout auto|off` (KMS default off pending [hardware validation](../testing/hardware-test.md#direct-scanout-unverified-on-hardware)): present eligible client dma-bufs without CPU wait or copy; import only when composition/capture requires pixels. Release after all use. Validate changed plane layouts; fall back on refusal.
- Vulkan composed KMS frames use compatible exported scanout targets and render fences when available, otherwise dumb buffers. Track target catch-up damage; deliver feedback on flip/vblank.
- `WM_TEST_TIME_SCALE` scales headless product deadlines, not frame pacing.

## KMS
- `--backend kms` leases logind DRM/input devices and presents on one connected output. Pause releases device use; resume accepts replacements. First completed flip disarms startup timeout; fatal display failure ends session.
- `--dry-run` and `--kms-snapshot DIR` inspect plans without live presentation. HDR scanout remains hardware-unverified. Per KMS connector: `output NAME { hdr = on|auto|off }` (`yes`, `no` alias `on`, `off`), else `output { hdr }`, else `--hdr on|off`, else automatic (HDR when the EDID reports PQ type 1 and the connector offers `HDR_OUTPUT_METADATA`, `Colorspace` BT2020_RGB, `max bpc` 10 and XR30). Startup logs `HDR on: <committed properties>` or the fallback reason (warn if explicit, info if automatic). Retry rejected HDR modes in SDR and restore connector properties on VT release/exit.

