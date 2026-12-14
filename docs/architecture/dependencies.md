# Third-party dependencies

## Selection boundary

Third-party crates are limited to cases where in-tree code is neither faster nor able to become faster. The [register](../../scripts/checks/dependency-register.toml) records direct/transitive dependencies, reasons, decisions and comparisons; `check-deps` keeps it consistent with the lockfile.

Dependency edges also follow the [component and library boundaries](component-boundaries.md#constraints).

## Accepted

Wayland protocols; PNG/WebP/JPEG decoding; flate2 for report ZIPs; HarfRust shaping; keyring crypto (no own cipher); regex-lite for tools only. Registered refusals: full regex (build time), rustybuzz/ttf-parser (unmaintained).

## Own code kept

GIF, SVG, keymap, D-Bus, X11, font rasterization and image processing. Share-real uses `stilra-dbus`, without an FFI shim. BMP/ICO/TIFF/PNM/PipeWire remain undecided in the register.

## Jpeg deviation

`zune-jpeg` improves full baseline/progressive decoding, but reduced progressive decoding is slower and retains full RGB memory. Stilra keeps EXIF, header/size limits and box-average reduction; damaged entropy can decode partially. [Image behavior](../behavior/behavior-rendering.md#image-decoding).
