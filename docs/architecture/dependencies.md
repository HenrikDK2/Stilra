# Third-party dependencies

## Rule
Accept third-party crates only if own code isn't and can't be faster. `scripts/checks/dependency-register.toml`: direct/transitive deps, reason, verdict, own-code comparison, measurements. `check-deps` rejects missing/stale lock entries or missing reasons/verdicts.

Interleave release runs on identical inputs; compare output equivalence, speed, memory, build/binary size, advisories. Record in register/commits, not duplicate tables; temp workspaces untracked.

## Accepted
Check register before edits. Wayland protocol crates, PNG/WebP/JPEG decoders, flate2 (report ZIPs), HarfRust, approved keyring crypto (no own cipher), regex-lite (tools only). Refused: full regex (build time), rustybuzz/ttf-parser (unmaintained).

## Own code kept
GIF, SVG, keymap, D-Bus, X11, font rasterization, image processing. Share-real uses stilra-dbus, no FFI shim. BMP/ICO/TIFF/PNM/PipeWire undecided; evidence in register.

## Jpeg deviation
`zune-jpeg`: faster full baseline/progressive decode despite slower reduced progressive decode/full RGB memory. Own EXIF, header/size limits, box-average reduction; partial decode for recoverable damaged entropy. [Image decoding](../behavior/behavior-rendering.md#image-decoding).
