# Stilra untrusted input and files

Treat every Wayland client, IPC or D-Bus peer, file, URI and path as untrusted. Check identity and permissions before acting. Bound work before allocation and validate lengths against available bytes. Test missing, malformed, empty and oversized inputs as well as partial failure and retry. Verify rollback and clean up resources after disconnects.

- Files share-guard paths, thumbnails and cache entries: swap one for a symlink between steps.
- Limits: Wayland and IPC connection caps, pending messages, SHM sizes, D-Bus bodies and PipeWire frames, plus overflow in offsets, strides and pixel counts.
- Polkit and portal permissions and `0700` runtime directories, before expensive work.
- Errors hidden by `let _ =`, `.ok()` or `unwrap_or`: reject them, and inject I/O and protocol failures.
- Parsers: malformed Wayland, IPC and D-Bus messages, themes, desktop entries, MIME data, images and SVGs return `Err`.
