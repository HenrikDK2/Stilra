# Animations

- `animations`: enabled yes (`animations=off` disables), speed 1.0 (0.1..10, divides duration); open ease-out 160ms, close ease-out 140ms, retile ease-out 180ms, workspace ease-out 200ms, focus ease 150ms. Motion: `off` or `linear|ease|ease-in|ease-out|ease-in-out` + duration. Theme: outline-active follows accent, tile-preview follows glass; #rrggbb/#rrggbbaa.
- Open fade/scale, close snapshot after client removal. Retile drawn geometry → target; workspace slides on gesture; focus animates outlines.
- Focus indicator shares outline fade; damage only outline strips or handle bar per color step, never window.
- Respect curves/durations/speed/reduced motion. Reload new animations only; reverse from current state.
- Drag/resize/fullscreen immediate; never delay input. Damage changed geometry only; park at rest.
- Tests: WM_TEST_TIME_SCALE, WM_TEST_ANIMATIONS=off, `WM_TEST_ANIMATION_FRAMES=<dir>`; dumps wait for rest.

# Translucency, blur, frost

- Window defaults: opacity 100%, blur 0, frost 0%; later app rules override per setting. Effects inherit in surface tree; fullscreen opaque/unblurred.
- Opacity/frost 0–100%; blur 0–65535 output px (Gaussian σ=radius/2). Apply blur only behind translucent pixels; sample lower scene, clamp edges. Frost mixes neutral gray + bounded noise. Correct premultiplied alpha.
- ext_background_effect_manager_v1/KDE blur stage local regions on commit; ext wins. Window effects override protocol blur; fullscreen ignores. Respect regions/lifetime/errors.
- Reuse valid backdrop; invalidate on contributing damage. Keep costly filters off critical path where possible; keep fallback/eventual repaint.
- Slideshow/background: [Wallpaper](#wallpaper), `rendering.wallpaper`.

# Wallpaper

- `wallpaper`: `path` image/recursive folder|`@default` (solid); `mode` fill|fit|stretch|center|tile|solid; `color` `#rrggbb`; `interval` positive duration|`@default` (static); `order` random|sorted; `transition` none|fade|slide|wipe; `duration` 600ms. [Config reference](behavior-config.md#default-config-reference).
- Standalone wallpaper: layer-shell background, swaybg-compatible options, per output. Fill crops; fit/center use background. Decode supported local images, skip unreadable, solid fallback.
- Sort by path; random avoids repeats in a row. Interval starts on presentation; direction/motion follow settings.
- wm launches enabled wallpaper; unchanged config keeps process, changed block restarts, failed child retries once. No idle redraw between slides.

# Image decoding
- In-process PNG/JPEG/WebP for viewer, wallpaper, thumbnails, icons; one decoder per format.
- Lenient damage, strict size: short/oversized WebP RIFF length; PNG missing final IEND CRC byte, trailing IDAT bytes or garbage in ignored chunks; JPEG damaged entropy: show decodable portion. Refuse unrecoverable files. Check 64 Mi pixel limit before allocation.
- JPEG 4:2:0/4:2:2/4:4:0 smooth chroma interpolation, not blocky edges. Reduced decode averages RGB, retains full-decode size.

# Text shaping
- Shape by run using font tables: Arabic joining/contextual forms; kerning follows font/variation axes, never across scripts.
- Soft hyphen U+00AD and zero-width space U+200B: no paint/width. One glyph/character; no ligature/mark-position substitutions. Glyph-count-changing run falls back to unshaped advances.

# Performance rules
See [performance](../performance/performance.md).
