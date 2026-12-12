# Third-party dependencies

## Rule
Lead-approved crates only where own code is not and cannot be faster. The canonical register is `scripts/checks/dependency-register.toml`: direct/transitive dependency, reason, verdict, own-code comparison and measurements. `check-deps` rejects missing or stale locked entries and missing reasons/verdicts.

Measure own vs candidate on identical inputs with interleaved release repeats; record output equivalence, speed, memory, build/binary size and advisories there. Temporary comparison workspaces remain untracked. Historical results belong in the register and commits, not a second table.

## Accepted
Wayland protocol crates; PNG/WebP/JPEG decoders; HarfRust shaping; approved keyring crypto (no own cipher); regex-lite for repository tools only. Full regex refused for build time; rustybuzz/ttf-parser refused as unmaintained. Consult register before changing dependencies.

## Own code kept
GIF, SVG, keymap, D-Bus, X11, font rasterization and image processing remain own code. Share-real uses stilra-dbus, no FFI shim. BMP/ICO/TIFF/PNM and PipeWire comparisons are undecided. See register for measured rationale.

## Jpeg deviation
`zune-jpeg` is accepted despite slower progressive reduced decode and full RGB memory for reduced images: full baseline/progressive decode is faster. Own EXIF, header/size limits and box-average reduction remain; recoverable damaged entropy decodes partially. Preserve these semantics per [image decoding](../behavior/behavior-rendering.md#image-decoding).
