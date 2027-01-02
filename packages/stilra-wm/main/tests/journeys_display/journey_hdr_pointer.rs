//! The pointer drawn into HDR frames (a plane-less output): Vulkan composes the frame
//! with one HDR output and with an HDR output beside an SDR one. Every pixel is held
//! to the value the documented behavior gives (docs/usage/display.md#hdr): the
//! theme sprite's pixels blend over the backdrop on SDR codes, premultiplied as the
//! Xcursor file stores them, and only then convert to PQ, not in light; off the
//! sprite each output shows the backdrop in its own encoding. White edges over this
//! dark green backdrop differ by up to 56 codes between the two blends.

use stilra_journey::{Codes, Desktop, Journey, Meta, Options, capture, hdr};

const HDR_POINTER: Meta = Meta {
    name: "hdr_pointer",
    risk: "with the pointer drawn into an HDR frame (no cursor plane) the frame falls back \
           to the CPU path, or the sprite lands on the wrong pixels, loses its opaque SDR \
           colours, blends its translucent edges in light instead of on SDR codes, or the \
           rest of the frame leaves the backdrop",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/core/api/src/sprite.rs",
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
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/state/src",
    ],
    replaces: "the removed journey suite.py SOFTWARE_CASES hdr-parity (the pointer in mixed \
               HDR/SDR frames ran only on the software renderer)",
    ..Meta::DEFAULT
};

const SIZE: (i32, i32) = (480, 320);
const BACKDROP: [u8; 3] = [90, 140, 60];
/// Shapes the default pointer may take in the session theme.
const SHAPE: &[&str] = &["default", "left_ptr"];

fn config(wm2_hdr: Option<&str>) -> String {
    let [r, g, b] = BACKDROP;
    let heads = wm2_hdr.map_or(String::new(), |hdr| {
        format!("output WM-1 {{\n hdr = yes\n}}\noutput WM-2 {{\n hdr = {hdr}\n}}\n")
    });
    let theme = format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n");
    let hdr = wm2_hdr.is_none().then_some("yes");

    hdr::config(hdr, " sdr-gamut = native\n", &format!("{heads}{theme}"))
}

fn far(got: [u16; 3], want: [u16; 3], tolerance: u16) -> bool {
    !capture::near(got, want, tolerance)
}

/// An SDR code in the ten-bit frame of an SDR output (8-bit scaled, as KMS widens it).
fn widened(color: [u8; 3]) -> [u16; 3] {
    color.map(|c| u16::from(c) * 4 + (u16::from(c) >> 6))
}

/// One image of the theme's pointer file: premultiplied `(dx, dy, [r, g, b, a])` from
/// the hotspot, transparent pixels left out.
struct Image(Vec<(i32, i32, [u8; 4])>);

impl Image {
    fn opaque(&self) -> impl Iterator<Item = (i32, i32, [u8; 3])> + '_ {
        let solid = self.0.iter().filter(|(_, _, argb)| argb[3] == 255);
        solid.map(|&(dx, dy, [r, g, b, _])| (dx, dy, [r, g, b]))
    }
}

/// Every image of the first of `SHAPE` in the session theme (Xcursor format).
fn images() -> Vec<Image> {
    let root = capture::cursor_theme();
    let path = SHAPE
        .iter()
        .map(|name| root.join(name))
        .find(|p| p.is_file());
    let path = path.unwrap_or_else(|| panic!("the theme has none of {SHAPE:?}"));
    let data = std::fs::read(&path).expect("read the cursor file");
    let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let (header, count) = (word(4) as usize, word(12) as usize);
    let entries = (0..count).map(|index| header + 12 * index);
    let images = entries.filter(|&entry| word(entry) == 0xFFFD_0002);

    images
        .map(|entry| {
            let at = word(entry + 8) as usize;
            let (size, width, height) = (word(at) as usize, word(at + 16), word(at + 20));
            let (hot_x, hot_y) = (word(at + 24) as i32, word(at + 28) as i32);
            let pixels = (0..width * height).filter_map(|pixel| {
                let [blue, green, red, alpha] = word(at + size + 4 * pixel as usize).to_le_bytes();
                let (col, row) = ((pixel % width) as i32, (pixel / width) as i32);

                (alpha != 0).then_some((col - hot_x, row - hot_y, [red, green, blue, alpha]))
            });
            Image(pixels.collect())
        })
        .collect()
}

/// The PQ codes of premultiplied `argb` over the backdrop, blended on 8-bit SDR codes.
fn over_backdrop([r, g, b, a]: [u8; 4]) -> [u16; 3] {
    let rest = 1.0 - f64::from(a) / 255.0;
    let blend = |c: u8, under: u8| (f64::from(c) + f64::from(under) * rest).round() as u8;
    let [br, bg, bb] = BACKDROP;

    capture::expected([blend(r, br), blend(g, bg), blend(b, bb)], true)
}

/// The theme image and hotspot inside `area` of `codes` whose opaque pixels all show
/// their SDR colours' PQ codes; its pixels as `(x, y)` in the frame.
fn placed(codes: &Codes, [x, y, w, h]: [i32; 4]) -> Vec<(i32, i32, [u8; 4])> {
    let images = images();
    let inside = |px: i32, py: i32| (x..x + w).contains(&px) && (y..y + h).contains(&py);
    // The codes once per image: the search compares them at every hotspot.
    let images = images.iter().map(|image| {
        let opaque = image.opaque();
        let wanted = opaque.map(|(dx, dy, rgb)| (dx, dy, capture::expected(rgb, true)));
        (image, wanted.collect::<Vec<_>>())
    });
    let images: Vec<_> = images.filter(|(_, wanted)| wanted.len() > 20).collect();
    let fits = |wanted: &[(i32, i32, [u16; 3])], hx: i32, hy: i32| {
        wanted.iter().all(|&(dx, dy, want)| {
            let (px, py) = (hx + dx, hy + dy);
            inside(px, py) && !far(codes.at(px as usize, py as usize), want, 1)
        })
    };

    let hotspots = (y - 48..y + h).flat_map(|hy| (x - 48..x + w).map(move |hx| (hx, hy)));
    let ((image, _), (hx, hy)) = hotspots
        .flat_map(|at| images.iter().map(move |image| (image, at)))
        .find(|((_, wanted), (hx, hy))| fits(wanted, *hx, *hy))
        .unwrap_or_else(|| panic!("no theme image of {SHAPE:?} fits the frame's pointer"));
    let at = image
        .0
        .iter()
        .map(|&(dx, dy, argb)| (hx + dx, hy + dy, argb));

    at.filter(|&(px, py, _)| inside(px, py)).collect()
}

/// Holds every pixel of `codes`: the sprite inside `area`, translucent edges included,
/// at its SDR blend's PQ codes; the rest at the backdrop of its output (`hdr` per
/// output, left to right).
fn assert_frame(codes: &Codes, area: [i32; 4], hdr: &[bool]) {
    let sprite = placed(codes, area);
    let mut want: Vec<Option<[u16; 3]>> = vec![None; codes.width * codes.height];

    for &(x, y, argb) in &sprite {
        want[y as usize * codes.width + x as usize] = Some(over_backdrop(argb));
    }

    let mut off = Vec::new();
    let backdrop = [widened(BACKDROP), capture::expected(BACKDROP, true)];

    for y in 0..codes.height {
        for x in 0..codes.width {
            let output = x / SIZE.0 as usize;
            let (got, expect) = (
                codes.at(x, y),
                want[y * codes.width + x].unwrap_or(backdrop[usize::from(hdr[output])]),
            );

            if far(got, expect, hdr::TOLERANCE.into()) {
                off.push(format!("({x}, {y}): {got:?} vs {expect:?}"));
            }
        }
    }

    assert!(
        off.is_empty(),
        "{} pixels differ from the SDR blend over the backdrop, first {:?}",
        off.len(),
        &off[..off.len().min(6)]
    );
}

fn start(journey: &mut Journey, text: &str) -> Codes {
    journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
    assert_eq!(journey.configure(text), Vec::<String>::new());
    journey.set_frames_cursor(true);
    journey.until_quiet(std::time::Duration::from_millis(100));
    journey.pointer_to(SIZE.0 / 3, SIZE.1 / 3);
    journey.frames(2);
    assert!(
        journey.composed_on_gpu(),
        "the HDR frame with the pointer in the light pass was not composed by Vulkan"
    );

    journey.codes()
}

#[test]
fn hdr_pointer() {
    let options = Options {
        size: SIZE,
        desktop: Desktop::Own(
            "the exact pixel check needs the case's uniform desktop-background colour",
        ),
        ..Options::default()
    };

    stilra_journey::run(&HDR_POINTER, options, |journey| {
        let codes = start(journey, &config(None));
        assert_frame(&codes, [0, 0, SIZE.0, SIZE.1], &[true]);
    });
}

#[test]
fn hdr_pointer_mixed() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        desktop: Desktop::Own(
            "the exact pixel check needs the case's uniform desktop-background colour",
        ),
        ..Options::default()
    };

    stilra_journey::run(&HDR_POINTER, options, |journey| {
        let codes = start(journey, &config(Some("no")));
        assert_frame(&codes, [0, 0, SIZE.0, SIZE.1], &[true, false]);
    });
}

stilra_journey::catalog!(HDR_POINTER);
