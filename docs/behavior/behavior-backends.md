# Backends

Stilra uses Vulkan for rendering. The normal desktop runs on DRM/KMS from a local Linux login session; headless mode renders to memory for development and tests.

## Renderer selection and recovery

By default, the desktop uses a GPU and headless sessions use Mesa's lavapipe software driver. `wm --renderer software` selects lavapipe explicitly. It is slower, but useful when diagnosing GPU problems.

Stilra attempts to fall back to lavapipe after a GPU failure. The Nix packages include the driver; if it is unavailable, the session cannot continue rendering.

## KMS

Live hardware currently supports one connected display. Physical multi-monitor support is not ready. HDR and direct scanout still need [hardware verification](../testing/hardware-test.md).

For normal use, start [stilra-session](../cli.md). For an isolated headless run, use the [development tools](../development/dev-shell.md).
