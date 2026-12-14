# Desktop behavior specification

The desktop, in interaction order. These references define behavior; [recorded findings](../architecture/limitations.md) distinguish known implementation gaps from the contract.

| Scene | Contracts |
| --- | --- |
| **Start and configure** | [Session and security](behavior-session.md), [config sources and settings](behavior-config.md) |
| **Open and arrange** | [Desktop model](behavior-intro.md), [input and shortcuts](behavior-input.md), [window lifecycle](behavior-windowing.md) |
| **Use the shell** | [Panel](behavior-panel.md), [notifications and desktop apps](behavior-surfaces.md), [Files](behavior-files.md) |
| **Launch and capture** | [Seek, screenshots, sharing and global shortcuts](behavior-capture.md) |
| **Render and present** | [Rendering](behavior-rendering.md), [display and buffers](behavior-display.md), [backends](behavior-backends.md) |

## Diagnostics

[Logs and issue reports](behavior-diagnostics.md).

## Trace contract

[Trace formats and event references](../architecture/trace-contract.md).
