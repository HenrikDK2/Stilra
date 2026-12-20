# Stilra untrusted input and files

Apply the base hostile-input checklist to every Wayland client, IPC or D-Bus peer, file, URI and path.

- Swap a Files share-guard path, thumbnail or cache entry for a symlink between steps. Verify directory handles and `O_NOFOLLOW` keep writes inside the intended root. Use `RENAME_NOREPLACE` for non-overwriting moves.
- Exercise Wayland and IPC connection caps, pending messages, SHM sizes, D-Bus bodies and PipeWire frame limits. Include overflow in offsets, strides and pixel counts.
- Validate Polkit and portal permissions and `0700` runtime directories before expensive work.
- Inject I/O and protocol failures. Reject `let _ =`, `.ok()` and `unwrap_or` that hide them.
- Feed malformed Wayland, IPC and D-Bus messages, themes, desktop entries, MIME data, images and SVGs to the parsers. Verify `Err` for invalid input.
