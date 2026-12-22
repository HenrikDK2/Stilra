# CLI

Use these commands to check settings or control a running desktop.
[Installation](install.md) covers setup; [development](../development/README.md)
covers builds, tests and isolated sessions.

## Start the desktop

The [installation guide](install.md#install) covers `stilra-session` and
display-manager setup through the NixOS module.

## Configuration

| Command | Purpose |
| --- | --- |
| `stilra config check` | Validate current settings. |
| `stilra config check PATH` | Validate another file. |
| `stilra config default` | Print defaults. |

See [configuration](configuration.md) for file locations, syntax and reload behavior.

## Desktop commands

Run these inside Stilra:

| Command | Purpose |
| --- | --- |
| `stilra output` | List [monitors](monitors.md#commands), or change one. |
| `stilra hdr status` | Show HDR status. |
| `stilra hdr auto` | Switch for visible HDR content. |
| `stilra hdr on` / `stilra hdr off` | Select HDR explicitly. |
| `stilra shortcuts` | List registered app shortcuts. |
| `stilra shortcuts manage APP` | Edit bindings for an app ID from the list. |
| `stilra report` | Save a diagnostic ZIP. |

Add `--persist` to save an HDR change. See [display requirements](display.md#hdr)
and [troubleshooting](troubleshooting.md) for limitations and reporting problems.

## Renderer selection and recovery

Vulkan scans out two images per output (a third while flips lag) on DRM/KMS.
`stilra-wm --renderer software` selects slow software rendering for diagnosis.
Profiles tag Vulkan allocations by category; `driver/untagged` is the remainder.

On NixOS, `stilra-session` starts `/run/wrappers/bin/stilra-wm` (root and `users` only),
which holds `CAP_SYS_NICE` only to create the startup device, loader-free, with a HIGH-priority queue: the
device-creation thread and threads it creates hold it until the drop, which runs before any
client. Any `VK_*`, Mesa, driver or `LD_*` override, or a second thread at startup, drops it
at once (`dropped: environment`, `dropped: threads`). The bounding set stays unchanged. The
greeter, other launches and later devices (GPU reset, hotplug, VT switch) use the default
priority; the `vk-global-priority` profile phase and the `privilege` log record `granted`,
`denied`, `missing` or `dropped`.

GPU recovery uses lavapipe from the system Mesa; without it the GPU is reopened at once,
as often as `--gpu-retry` allows.
Renderer replacement retries unchanged GPU buffers. Failed completion restores sources
or requests repaints for texture-only images.
Each window's last shared-memory buffer is kept for this, even after its app destroys it,
unless the app uses over half its pool budget.
