# Third-party dependencies

## Rule
Third-party crates are allowed. The lead decides and records each in `scripts/checks/dependency-register.toml`; never where own code is or can be faster. `check-deps` (in `just lint`) fails on a locked third-party crate without an entry, an entry for a crate no longer locked, and an entry without reason or verdict. Reason for the rule: own code that matches a library's speed is smaller to audit and builds faster; a library that is measurably faster, equal on output and maintained removes code we would otherwise carry. The register holds one entry per locked crate (direct or transitive) and one per own implementation area that was compared.

Process: measure own against the library on the same inputs (interleaved repeats, release profile), record numbers and advisories in the register, then replace or keep. Candidate benches live in `bench/dependency-bench` (own workspace, not a member; scripts `gen-inputs.sh`, `run-all.sh`, `repeat.sh`, `build-sizes.sh`). Numbers are from a noisy 4 vCPU cloud container (±30 % between repeats) and are worker-measured.

## Accepted
| Crate | Replaces / role | Measured reason |
| --- | --- | --- |
| `wayland-*` | protocol stack | no own code competes; own `stilra-wlclient` sits on top |
| `png` | own PNG decoder (553 lines) | 1.5-2.9x faster, peak memory 0.64-1.0x own at 4K/8K, pixel-identical on every colour type, depth, Adam7, tRNS |
| `image-webp` | own WebP (1987 lines) | lossy 28.2 vs 19.3 ms, lossless 45.6 vs 24.9 ms; pixel-identical on 150 generated files |
| `zune-jpeg` | own JPEG (804 lines) | see [jpeg deviation](#jpeg-deviation) |
| `harfrust` | own GPOS/GSUB shaping (340 lines) | 400 lines at 14 px: 2.6 vs 3.8 ms; advances equal within 1/64 px on Latin, Cyrillic, Greek; variable-weight kerning follows GPOS variations. `rustybuzz`/`ttf-parser` refused: unmaintained (RUSTSEC-2026-0206/0192) |
| `aes`, `cbc`, `hkdf`, `sha2`, `crypto-bigint` 0.7.12, `zeroize` | gcr secret exchange of `stilra-polkit` | no own cipher by decision; crypto-bigint bumped from 0.6.1 for RUSTSEC-2026-0387 |
| `regex-lite` | pattern checks in `tools/dev` only | never linked into product crates; full `regex` refused (build time) |

## Own code kept
| Area | Library compared | Measured reason |
| --- | --- | --- |
| GIF decode | `gif` 0.14 | own 0.6 vs 1.05 ms |
| SVG | `resvg` 0.51 | own not slower (24 px 38 vs 53 ms; 256 px 361-385 vs 388-576 ms); build 6.6 vs 14.2 s, binary +203 KB vs +1.32 MB |
| Keymap | `xkbcommon` 0.9 | lookup 1M keys 6.7 vs 27-47 ms; no C library, no FFI `unsafe` |
| D-Bus (`stilra-dbus`) | `zbus` 6.6 | marshalling mixed (decode Notify 32-35 vs 16-18 ms, encode equal); 23 dependents; `zvariant` unmaintained (RUSTSEC-2026-0370). The share-real portal client uses `stilra-dbus`, no FFI shim |
| X11 | `x11rb` 0.14 | 20000 round trips 335-387 vs 664-726 ms (latency path 2x faster) |
| Font rasteriser and variable weight | `fontdue` 0.9 | fontdue is faster per glyph but has no variable-weight axis; own sits on `stilra-raster` |
| Encode, scale, thumbnails, effects | none | outside the decoder comparison |
| BMP, ICO, TIFF, PNM | `tiff` 0.11 | not measurable in cloud (no representative inputs, rare formats); undecided, nothing replaced |
| PipeWire (`stilra-pipewire`) | `pipewire` 0.10 (C `libpipewire`), `pipewire-native` 0.2 | not measured; one dependent (`wm-portal`); undecided |

## Jpeg deviation
`zune-jpeg` is accepted although it breaks "never where own is faster" for one case: progressive JPEG reduced (scaled) decode is 1.1-1.3x slower (1080p half 41 → 53 ms, eighth 33 → 36 ms) and reduced decodes hold full RGB (41 MB for 12 MP against 7 MB). The common case, baseline decode, is about 2x faster (1080p full 56 → 13 ms; half 27 → 22 ms), progressive full decode 77 → 40 ms, and 804 own lines are gone. Own EXIF, header limits and a box-average reduction stay as a shim. Damaged entropy data now decodes partially instead of being refused. Recorded as a decided deviation in [migration](../migration-2026-12.md#e-deviations).
