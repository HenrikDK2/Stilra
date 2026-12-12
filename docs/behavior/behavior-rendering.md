# Animations

- `animations`: enabled yes (`animations = off` disables), speed 1.0 (0.1..10; divides durations), open ease-out 160ms, close ease-out 140ms, retile ease-out 180ms, workspace ease-out 200ms, focus ease 150ms. Each `<curve> <duration>` or `off`. Theme: `outline-active` defaults to accent, `tile-preview` defaults to glass; #rrggbb/#rrggbbaa.
- Open fades/scales in; close animates a snapshot after client removal. Retile moves from current drawn geometry to target; workspace gestures slide; focus animates outlines.
- The focus indicator reuses the focus fade of the window outline. Each color step damages only the outline strips, or only the handle bar for the `handle` style, never the window.
- Respect configured curves, durations, speed and reduced motion. Reload affects new animations; reversals start from current state.
- Drag/resize/fullscreen respond immediately; input never waits for animations. Damage changed geometry only; park when settled.
- Tests: `WM_TEST_TIME_SCALE`, `WM_TEST_ANIMATIONS=off`, `WM_TEST_ANIMATION_FRAMES=<dir>`; dumps wait for rest.

# Translucency, blur, frost

- Window defaults: opacity 100%, blur 0, frost 0%; later matching app rules override per setting. Effects inherit through surface trees; fullscreen is opaque and unblurred.
- Opacity and frost use 0–100%; blur radius 0–65535 output pixels (Gaussian σ = radius/2). Apply only behind translucent pixels; sample lower scene and clamp at output edges. Frost mixes toward neutral gray with bounded noise. Composite premultiplied alpha correctly.
- `ext_background_effect_manager_v1` and KDE blur stage surface-local regions on commit; ext takes precedence. Window effects override protocol blur; fullscreen ignores it. Respect region boundaries and protocol lifetime/errors.
- Reuse valid backdrop work and invalidate from contributing damage. Keep expensive filters outside critical paths when possible; preserve fallback and eventual repaint.

- `wallpaper`: path image or recursive folder; mode fill/fit/stretch/center/tile/solid; color background; interval absent = static; order random/sorted; transition none/fade/slide/wipe; duration (e.g. 600ms). See [native defaults](behavior-config.md#default-config-reference).
- Standalone `wallpaper` uses layer-shell background and swaybg-compatible options, scoped by output. Fill crops; fit/center use background color. Decode supported local images; skip unreadable entries and fall back to solid color.
- Sorted slides follow path order; random avoids immediate repeats. Interval starts after presentation; transition direction and motion respect settings.
- wm launches wallpaper when enabled; unchanged config preserves process, changed block restarts, failed child retries once. No idle redraw between slides.

# Image decoding
- PNG, JPEG and WebP decode in-process for the viewer, wallpaper, thumbnails and icons; one decoder per format serves all callers.
- Lenient on damage, strict on size: a WebP with a short or oversized RIFF length, a PNG missing its final IEND CRC byte or carrying trailing IDAT bytes or garbage in ignored chunks, and a JPEG with damaged entropy data show what decodes; unrecoverable files are refused. Dimensions are checked against the 64 Mi pixel limit before any buffer is allocated.
- JPEG 4:2:0, 4:2:2 and 4:4:0 chroma is upsampled with smooth interpolation, so colour edges are soft, not blocky. Reduced-size decode (previews, thumbnails) averages RGB and keeps the full-decode size.

# Text shaping
- Text is shaped per run with the font's own tables: Arabic letters join and take contextual forms; kerning follows the font and its variation axes but not across script boundaries.
- Soft hyphen (U+00AD) and zero-width space (U+200B) draw nothing and take no width. One glyph is drawn per character: ligature and mark-positioning substitutions stay off, and a run whose shaping would change the glyph count falls back to unshaped advances.

# Performance rules
See [performance](../performance/performance.md).
