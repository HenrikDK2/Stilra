# Stilra untrusted input and files

Apply the base [hostile-input checklist](../../../.agent-harness/docs/agents/checklists/hostile-input.md) to every Wayland client, IPC or D-Bus peer, file, URI and path. In Stilra, also cover:

- Files share-guard paths, thumbnails and cache entries: swap one for a symlink between steps.
- Limits: Wayland and IPC connection caps, pending messages, SHM sizes, D-Bus bodies and PipeWire frames, plus overflow in offsets, strides and pixel counts.
- Polkit and portal permissions and `0700` runtime directories, before expensive work.
- Errors hidden by `let _ =`, `.ok()` or `unwrap_or`: reject them, and inject I/O and protocol failures.
- Parsers: malformed Wayland, IPC and D-Bus messages, themes, desktop entries, MIME data, images and SVGs return `Err`.
