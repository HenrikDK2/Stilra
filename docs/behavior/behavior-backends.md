# Backends

`--backend headless [--size WxH]`: render to memory, virtual test/bench input.

## Renderer selection and recovery
- Vulkan only, no CPU compositor. `--renderer vulkan|auto|software`: auto (default): GPU on KMS, lavapipe (CPU Vulkan) headless; vulkan tries GPU everywhere; software uses lavapipe. GPU open failure: lavapipe fallback, log reason, display notice once/session. Missing lavapipe: fatal, name driver. `WM_VK_RENDER_NODE`: node or 0 for lavapipe. Nix ships lavapipe; NixOS enables hardware.graphics.
- Same SDR/HDR, effects, capture on GPU/lavapipe. Publish capture only after fence completion.
- Vulkan loss: log/trace once, free GPU resources, repaint on lavapipe (failure fatal). Keep available pixels (failed imports may be black); continue capture. `--gpu-retry COUNT[:SECONDS]` default 1:5 (0 disables); restore supported modifiers/repaint on recovery.
- Headless fault injection: `WM_TEST_DEVICE_LOST=<submit|fence|import|copy>:<file>`; optional `WM_TEST_DEVICE_LOST_EVENTS=<socket>`.

## Scanout planning and test controls
- Eligible opaque content on primary/overlay/cursor planes: respect geometry, color, effects, format/modifier, z-order, acquire fences. Compose incompatible content; cache rejected plane/format/modifier sets.
- `--planes default[,overlays=N][,cursor=off|SIZE][,primary=FMT+FMT][,noscale][,tiled]` and `--kms-fake default|reject=PLANE:FOURCC[:MOD],noimport=FOURCC`: headless KMS capabilities/refusals.
- `--scanout auto|off` (KMS default off pending [hardware validation](../testing/hardware-test.md#direct-scanout-unverified-on-hardware)): scan out eligible client dma-bufs without CPU wait/copy. Import only for composition/capture; release after all use. Check changed plane layouts, fallback on refusal.
- Vulkan KMS composition: compatible exported scanout targets/render fences, else dumb buffers. Track target catch-up damage; feedback on flip/vblank.
- `WM_TEST_TIME_SCALE`: headless product deadlines only, not frame pacing.

## KMS
- `--backend kms`: lease logind DRM/input, present one connected output. Release on pause; accept replacements on resume. First completed flip disarms startup timeout; fatal display failure ends session.
- `--dry-run`, `--kms-snapshot DIR`: inspect plans without live presentation. HDR scanout unverified on hardware. HDR precedence: named output hdr=on|auto|off (yes/no alias on/off), common output hdr, --hdr on|off, else auto. Auto requires EDID PQ type 1, HDR_OUTPUT_METADATA, Colorspace BT2020_RGB, max bpc 10, XR30. Log `HDR on: <committed properties>` or fallback reason (explicit warn, auto info). Retry rejected HDR in SDR; restore connector properties on VT release/exit.
