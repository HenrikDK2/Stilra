# Third-party dependencies

## Rule
Lead-approved crates only when own code isn't and can't be faster. `scripts/checks/dependency-register.toml` is canonical: direct/transitive dependency, reason, verdict, own-code comparison, measurements. `check-deps` rejects missing/stale locked entries or missing reasons/verdicts.

Interleave release repeats on identical inputs; compare equivalence, speed, memory, build/binary size, advisories. Record in register/commits; temporary workspaces untracked, no duplicate table.

## Accepted
Wayland protocol crates, PNG/WebP/JPEG decoders, HarfRust, approved keyring crypto (no own cipher), regex-lite (tools only). Full regex refused (build time); rustybuzz/ttf-parser refused (unmaintained). Check register before changes.

## Own code kept
GIF, SVG, keymap, D-Bus, X11, font rasterization, image processing. Share-real uses stilra-dbus, no FFI shim. BMP/ICO/TIFF/PNM/PipeWire comparisons undecided; measured rationale in register.

## Jpeg deviation
`zune-jpeg`: faster full baseline/progressive decode despite slower reduced progressive decode/full RGB memory. Own EXIF, header/size limits, box-average reduction; partial decode of recoverable damaged entropy. [Image decoding](../behavior/behavior-rendering.md#image-decoding).
