//! HDR output pixels: the pointer as the SDR transform of its sprite (`hdr_cursor`) and
//! the blue-noise dither of SDR gradients (`hdr_dither`), read as PQ codes.

#[path = "journey_hdrb_support/window.rs"]
mod window;

use stilra_journey::capture;
use stilra_journey::{Codes, Control, Journey, Meta, Options};
use window::Window;

const HDR_CURSOR: Meta = Meta {
    name: "hdr_cursor",
    risk: "the pointer on an HDR output shows raw sRGB codes (a plane or CPU sprite outside \
           the SDR-to-PQ transform), keeps its old sprite after a move, or ignores a client's \
           cursor shape",
    doc: "docs/usage/shortcuts.md#cursor-shape",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/core/api/src/sprite.rs",
        "packages/stilra-wm/main/src/handlers/seat/cursor_shape.rs",
        "packages/stilra-wm/input/src/cursor.rs",
        "packages/stilra-wm/input/src/cursor_theme.rs",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-pixels/src/lazy.rs",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/links/src/cursor_shape.rs",
        "packages/stilra-wm/proto-base/src/handlers/seat/cursor_shape.rs",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/state/src",
    ],
    replaces: "python journey hdr_cursor.py hdr_cursor (case hdr-cursor; Seek's text field \
               replaced by an in-process client asking for the text shape)",
    ..Meta::DEFAULT
};

const HDR_DITHER: Meta = Meta {
    name: "hdr_dither",
    risk: "an SDR gradient on an HDR output bands: PQ rounding without the static blue-noise \
           dither misses the exact code of a flat step, or the dither changes between \
           identical frames",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/view-model/src/output_kernel.rs",
        "packages/stilra-wm/main/tests/unit/render/hdr_surface/pixels.rs",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-pixels/src/lazy.rs",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scene/src/pixels.rs",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/state/src",
    ],
    replaces: "python journey hdr_dither.py hdr_dither (case hdr-dither, Vulkan renderer; \
               the software renderer pass stays in Python)",
    ..Meta::DEFAULT
};

/// hdr_sdr_match.py: one code of PQ rounding.
const TOLERANCE: u16 = 1;
/// Share of opaque sprite pixels that must show their PQ code.
const HIT_RATIO: f64 = 0.9;
/// The sprite may sit a pixel or two off its hotspot (output scale rounding).
const REACH: i32 = 2;
const GRAY: u8 = 90;

/// One sprite's opaque pixels as `(dx, dy, PQ code)` from the hotspot. Every score compares
/// them at 25 places, so their codes are computed once.
type Coded = Vec<(i32, i32, [u16; 3])>;

fn coded(names: &[&str]) -> Vec<Coded> {
    let sprites = capture::sprites(names).into_iter();
    let code = |(dx, dy, rgb)| (dx, dy, capture::expected(rgb, true));

    sprites
        .map(|sprite| sprite.opaque.into_iter().map(code).collect())
        .collect()
}

/// Share of `sprite`'s opaque pixels at hotspot `(x, y)` showing the PQ code of their color.
fn hits(codes: &Codes, sprite: &Coded, x: i32, y: i32) -> f64 {
    let inside = |px: i32, py: i32| {
        (0..codes.width as i32).contains(&px) && (0..codes.height as i32).contains(&py)
    };

    let hit = sprite
        .iter()
        .filter(|(dx, dy, _)| inside(x + dx, y + dy))
        .filter(|(dx, dy, want)| {
            let got = codes.at((x + dx) as usize, (y + dy) as usize);
            capture::near(got, *want, TOLERANCE)
        })
        .count();

    hit as f64 / sprite.len().max(1) as f64
}

/// Best score of any image size of a shape within [`REACH`] of `(x, y)`.
fn best(codes: &Codes, sprites: &[Coded], x: i32, y: i32) -> f64 {
    let offsets = (-REACH..=REACH).flat_map(|dx| (-REACH..=REACH).map(move |dy| (dx, dy)));
    offsets
        .flat_map(|(dx, dy)| sprites.iter().map(move |s| hits(codes, s, x + dx, y + dy)))
        .fold(0.0, f64::max)
}

/// Waits until the frame shows `shape` as PQ-coded SDR pixels at `(x, y)`, clearly
/// better than each of `others`; returns that frame.
fn assert_sprite(
    journey: &mut Journey,
    (x, y): (i32, i32),
    shape: &[&str],
    others: &[&[&str]],
) -> Codes {
    let sprites = coded(shape);
    assert!(!sprites.is_empty(), "the theme has none of {shape:?}");
    let rivals: Vec<_> = others.iter().map(|names| coded(names)).collect();
    let mut seen = Vec::new();

    for _ in 0..60 {
        let codes = journey.codes();
        let score = best(&codes, &sprites, x, y);
        let rival = rivals
            .iter()
            .map(|r| best(&codes, r, x, y))
            .fold(0.0, f64::max);
        seen.push((score, rival));

        if score >= HIT_RATIO && score > rival + 0.1 {
            return codes;
        }

        journey.frames(1);
    }

    panic!(
        "HDR pointer {shape:?} never matched its SDR transform at ({x}, {y}): \
         scores (hit, best rival) {:?}",
        &seen[seen.len() - 3..]
    );
}

fn point(journey: &mut Journey, (x, y): (i32, i32)) {
    journey.pointer_to(x, y);
    journey.frames(1);
}

/// A point inside `app_id`'s content at fractions `(fx, fy)` of it.
fn inside(journey: &Journey, app_id: &str, (fx, fy): (f64, f64)) -> (i32, i32) {
    let [x, y, w, h] = journey.content(app_id);

    (
        x + (f64::from(w) * fx) as i32,
        y + (f64::from(h) * fy) as i32,
    )
}

const DEFAULT: &[&str] = &["default", "left_ptr"];
const TEXT: &[&str] = &["text", "xterm"];
const POINTER: &[&str] = &["pointer"];
const GRABBING: &[&str] = &["grabbing"];

#[test]
fn hdr_cursor() {
    let options = Options {
        size: (960, 540),
        ..Options::default()
    };

    stilra_journey::run(&HDR_CURSOR, options, |journey| {
        capture::install_edid(&capture::edid());
        assert_eq!(
            journey.configure(&capture::hdr_config(true, " sdr-gamut = native\n")),
            Vec::<String>::new()
        );
        journey.set_frames_cursor(true);
        let gray = u32::from_be_bytes([0, GRAY, GRAY, GRAY]);
        let client = journey.add_client();
        journey.client(client).create_window("backdrop", gray);
        journey.until("the backdrop to map", |j| !j.windows().is_empty());
        journey.frames(2);

        let first = inside(journey, "backdrop", (0.3, 0.5));
        point(journey, first);
        assert_sprite(journey, first, DEFAULT, &[TEXT, POINTER, GRABBING]);

        // A pointer-only move recomposes the old and the new sprite rectangles.
        let second = inside(journey, "backdrop", (0.6, 0.3));
        point(journey, second);
        let codes = assert_sprite(journey, second, DEFAULT, &[TEXT, POINTER, GRABBING]);
        let (ox, oy) = (first.0 as usize, first.1 as usize);
        let backdrop = capture::expected([GRAY; 3], true);
        assert!(
            capture::near(codes.at(ox, oy), backdrop, TOLERANCE)
                && codes.at(ox, oy) == codes.at(ox + 12, oy + 12),
            "the old pointer position kept its sprite: {:?}, backdrop {backdrop:?}",
            codes.at(ox, oy)
        );

        // A client cursor-shape request (a text field) shows the I-beam.
        let paint = move |w: i32, h: i32| vec![gray; (w * h) as usize];
        let mut field = Window::open(journey, "field", false, window::TEXT, Box::new(paint));
        journey.until("the field to map", |j| j.windows().len() == 2);
        journey.frames(2);
        let target = inside(journey, "field", (0.5, 0.5));
        point(journey, target);
        field.until(journey, "the field to set its shape", |state| {
            state.shaped > 0
        });
        assert_sprite(journey, target, TEXT, &[DEFAULT, POINTER, GRABBING]);
    });
}

/// Rows of 4x4 blocks read in every gradient step, from two pixels below its top.
const BLOCK: usize = 4;
const BLOCK_ROWS: usize = 6;
/// Mean-code error allowed for a 4x4 block: aligned blocks of the blue-noise tile stay
/// under 0.2; plain rounding misses by up to 0.5 (hdr_dither.py LIMIT).
const LIMIT: f64 = 0.3;
/// Output width: 1792 / 256 gives 7-pixel steps (hdr_dither.py needs at least 6).
const DITHER_SIZE: (i32, i32) = (1792, 448);

/// `(gray, x, y, w, h)` of the bars `scale-gradient` paints: bar i is gray i from
/// x = ceil(i W / 256). The first 24 and last 8 bars meet the screen edges.
fn steps(width: usize, height: usize) -> Vec<(u8, usize, usize, usize, usize)> {
    let edges: Vec<usize> = (0..=256).map(|i| (i * width).div_ceil(256)).collect();

    (24..248)
        .map(|i| {
            (
                i as u8,
                edges[i],
                height / 4,
                edges[i + 1] - edges[i],
                height / 2,
            )
        })
        .collect()
}

/// `(error, gray, channel, mean, want)` of the block mean farthest from its exact code.
fn worst_block(codes: &Codes, native: bool) -> (f64, u8, usize, f64, f64) {
    let mut worst = (0.0, 0, 0, 0.0, 0.0);

    for (gray, x, y, w, h) in steps(codes.width, codes.height) {
        assert!(
            w >= BLOCK + 2 && h >= BLOCK + 2 + BLOCK * BLOCK_ROWS,
            "step {gray}: {w}x{h}"
        );
        let want = capture::ideal([gray; 3], native, capture::WHITE);

        for top in (y + 2..y + 2 + BLOCK * BLOCK_ROWS).step_by(BLOCK) {
            let block = codes.area([x + 1, top, BLOCK, BLOCK]);

            for channel in 0..3 {
                let sum: f64 = block.iter().map(|pixel| f64::from(pixel[channel])).sum();
                let mean = sum / block.len() as f64;
                let error = (mean - want[channel]).abs();

                if error > worst.0 {
                    worst = (error, gray, channel, mean, want[channel]);
                }
            }
        }
    }

    worst
}

/// Opens the gradient window and returns its first frame within [`LIMIT`].
fn gradient(journey: &mut Journey, label: &str, native: bool) -> Codes {
    let paint = |w: i32, h: i32| {
        let row: Vec<u32> = (0..w)
            .map(|x| {
                let gray = (x * 256 / w) as u8;
                u32::from_be_bytes([0, gray, gray, gray])
            })
            .collect();
        row.repeat(h as usize)
    };

    let card = Window::open(journey, "gradient", true, None, Box::new(paint));
    let (w, h) = DITHER_SIZE;
    assert_eq!(card.state.drawn, Some((w, h)), "the gradient is fullscreen");
    let mut last = String::new();

    for _ in 0..30 {
        journey.frames(1);
        let codes = journey.codes();

        if (codes.width, codes.height, codes.maxval) != (w as usize, h as usize, 1023) {
            last = format!(
                "frame {}x{} maxval {}",
                codes.width, codes.height, codes.maxval
            );
            continue;
        }

        let (off, gray, channel, mean, want) = worst_block(&codes, native);
        last = format!(
            "worst block gray {gray} channel {channel}: mean {mean:.3}, ideal {want:.3}, \
             off by {off:.3} codes (limit {LIMIT})"
        );

        if off <= LIMIT {
            drop(card);
            journey.until("the gradient to close", |j| j.windows().is_empty());
            return codes;
        }
    }

    panic!("{label}: the gradient never smoothed: {last}");
}

#[test]
fn hdr_dither() {
    let options = Options {
        size: DITHER_SIZE,
        ..Options::default()
    };

    stilra_journey::run(&HDR_DITHER, options, |journey| {
        capture::install_edid(&capture::edid());

        for gamut in ["native", "srgb"] {
            let native = gamut == "native";
            let config = capture::hdr_config(true, &format!(" sdr-gamut = {gamut}\n"));
            assert_eq!(journey.configure(&config), Vec::<String>::new());
            let first = gradient(journey, &format!("HDR {gamut}"), native);
            let second = gradient(journey, &format!("HDR {gamut} again"), native);
            let all = steps(first.width, first.height);
            let (_, left, top, _, height) = all[0];
            let right = all[all.len() - 1].1 + all[all.len() - 1].3;
            let span = [left, top, right - left, height];
            assert!(
                first.area(span) == second.area(span),
                "{gamut}: identical input gave different gradient frames"
            );
        }
    });
}

stilra_journey::catalog!(HDR_CURSOR, HDR_DITHER);
