//! The pointer drawn into HDR frames (a plane-less output): Vulkan composes the frame
//! with one HDR output and with an HDR output beside an SDR one, and matches the CPU
//! path within one PQ code everywhere, translucent sprite edges included: they blend
//! on SDR codes before the PQ conversion (behavior-display.md, HDR), not in light.
//! White edges over this dark green backdrop differ by up to 56 codes between the two.
//!
//! The CPU path's mixed frame draws no pointer (backend/headless.rs `write_mixed`), so
//! the mixed sprite is held to the CPU frame of the same scene with both outputs HDR:
//! an HDR output's pixels do not depend on its neighbour's mode.

use stilra_journey::{Clock, Codes, Control, Input, Journey, Meta, Options, capture, hdr};

const HDR_POINTER: Meta = Meta {
    name: "hdr_pointer",
    risk: "with the pointer drawn into an HDR frame (no cursor plane) the frame falls back \
           to the CPU path (always, beside an SDR output), or the sprite lands on the wrong \
           pixels, loses its opaque SDR colours, blends its translucent edges in light \
           instead of on SDR codes, or leaves the rest of the frame unlike the \
           CPU path's",
    doc: "docs/behavior/behavior-display.md#hdr",
    paths: &[
        "packages/wm/wm/src/render/gpu",
        "packages/wm/wm/src/backend/sprite.rs",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/suite.py SOFTWARE_CASES hdr-parity (the pointer in mixed \
               HDR/SDR frames ran only on the software renderer)",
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

/// Pixels of `area` where `gpu` and `cpu` differ by more than `tolerance` and `skip`
/// does not hold, as `(x, y): gpu vs cpu`.
fn differences(
    gpu: &Codes,
    cpu: &Codes,
    [x, y, w, h]: [i32; 4],
    tolerance: u16,
    skip: impl Fn(i32, i32) -> bool,
) -> Vec<String> {
    let mut off = Vec::new();

    for py in y.max(0)..(y + h).min(gpu.height as i32) {
        for px in x.max(0)..(x + w).min(gpu.width as i32) {
            let (vulkan, oracle) = (
                gpu.at(px as usize, py as usize),
                cpu.at(px as usize, py as usize),
            );

            if !skip(px, py) && far(vulkan, oracle, tolerance) {
                off.push(format!("({px}, {py}): {vulkan:?} vs {oracle:?}"));
            }
        }
    }

    off
}

fn assert_none(off: &[String], what: &str) {
    assert!(
        off.is_empty(),
        "{what}: {} pixels, first {:?}",
        off.len(),
        &off[..off.len().min(6)]
    );
}

/// The sprite in `codes`: the bounding box of pixels of `area` unlike the backdrop
/// code at its corner.
fn sprite_box(codes: &Codes, [x, y, w, h]: [i32; 4]) -> [i32; 4] {
    let backdrop = codes.at(x as usize + 2, y as usize + 2);
    let mut found = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);

    for py in y..y + h {
        for px in x..x + w {
            if far(
                codes.at(px as usize, py as usize),
                backdrop,
                hdr::TOLERANCE.into(),
            ) {
                found = (
                    found.0.min(px),
                    found.1.min(py),
                    found.2.max(px),
                    found.3.max(py),
                );
            }
        }
    }

    assert!(
        found.2 >= found.0,
        "no pointer sprite in {:?}",
        [x, y, w, h]
    );

    [
        found.0,
        found.1,
        found.2 - found.0 + 1,
        found.3 - found.1 + 1,
    ]
}

/// The opaque pixels of the theme sprite placed where `oracle` shows it: the image and
/// hotspot inside `area` whose opaque pixels all show their SDR colour's PQ code.
fn opaque(oracle: &Codes, [x, y, w, h]: [i32; 4]) -> Vec<(i32, i32)> {
    let sprites = capture::sprites(SHAPE);
    assert!(!sprites.is_empty(), "the theme has none of {SHAPE:?}");

    let fits = |sprite: &capture::Sprite, hx: i32, hy: i32| {
        sprite.opaque.iter().all(|&(dx, dy, rgb)| {
            let (px, py) = (hx + dx, hy + dy);
            (x..x + w).contains(&px)
                && (y..y + h).contains(&py)
                && !far(
                    oracle.at(px as usize, py as usize),
                    capture::expected(rgb, true),
                    hdr::TOLERANCE.into(),
                )
        })
    };

    let hotspots = (y - 48..y + h).flat_map(|hy| (x - 48..x + w).map(move |hx| (hx, hy)));
    let (sprite, (hx, hy)) = hotspots
        .flat_map(|at| sprites.iter().map(move |sprite| (sprite, at)))
        .filter(|(sprite, _)| !sprite.opaque.is_empty())
        .find(|(sprite, (hx, hy))| fits(sprite, *hx, *hy))
        .unwrap_or_else(|| panic!("no theme sprite of {SHAPE:?} fits the CPU frame's pointer"));

    sprite
        .opaque
        .iter()
        .map(|&(dx, dy, _)| (hx + dx, hy + dy))
        .collect()
}

/// The frame of the current scene on Vulkan, then on the CPU path.
fn frames(journey: &mut Journey) -> (Codes, Codes) {
    journey.frames(2);
    let gpu = journey.codes();
    assert!(
        journey.composed_on_gpu(),
        "the HDR frame with the pointer in the light pass was composed by the CPU path, \
         not Vulkan"
    );
    let cpu = cpu_frame(journey);

    (gpu, cpu)
}

fn cpu_frame(journey: &mut Journey) -> Codes {
    journey.compose_on_cpu(true);
    journey.frames(2);
    assert!(
        !journey.composed_on_gpu(),
        "the oracle frame is the CPU path's"
    );
    let cpu = journey.codes();
    journey.compose_on_cpu(false);
    journey.frames(2);

    cpu
}

/// Holds the sprite of `gpu` inside `area` to `oracle`: the same box, the theme's opaque
/// pixels at their SDR colours' PQ codes, and every pixel of the box, translucent edges
/// included, within one code. Returns the box.
fn assert_sprite(gpu: &Codes, oracle: &Codes, area: [i32; 4]) -> [i32; 4] {
    let want = sprite_box(oracle, area);
    assert_eq!(
        sprite_box(gpu, area),
        want,
        "the Vulkan sprite box, CPU's is {want:?}"
    );
    let solid = opaque(oracle, area);
    assert!(solid.len() > 20, "{} opaque sprite pixels", solid.len());
    assert_eq!(
        opaque(gpu, area),
        solid,
        "the Vulkan sprite's opaque pixels"
    );

    let edges = differences(gpu, oracle, want, hdr::TOLERANCE.into(), |_, _| false);
    assert_none(&edges, "sprite pixels differ from the CPU path");

    want
}

fn start(journey: &mut Journey, text: &str) {
    journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
    assert_eq!(journey.configure(text), Vec::<String>::new());
    journey.set_frames_cursor(true);
    journey.until_quiet(std::time::Duration::from_millis(100));
    journey.input(Input::PointerTo {
        x: f64::from(SIZE.0 / 3),
        y: f64::from(SIZE.1 / 3),
    });
}

fn whole(codes: &Codes) -> [i32; 4] {
    [0, 0, codes.width as i32, codes.height as i32]
}

fn inside(rect: [i32; 4]) -> impl Fn(i32, i32) -> bool {
    let [x, y, w, h] = rect;
    move |px, py| (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

#[test]
fn hdr_pointer() {
    let options = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&HDR_POINTER, options, |journey| {
        start(journey, &config(None));
        let (gpu, cpu) = frames(journey);
        let sprite = assert_sprite(&gpu, &cpu, whole(&gpu));
        let off = differences(
            &gpu,
            &cpu,
            whole(&gpu),
            hdr::TOLERANCE.into(),
            inside(sprite),
        );
        assert_none(&off, "the frame off the sprite differs from the CPU path");
    });
}

#[test]
fn hdr_pointer_mixed() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    };

    stilra_journey::run(&HDR_POINTER, options, |journey| {
        start(journey, &config(Some("no")));
        let (gpu, cpu) = frames(journey);
        let left = [0, 0, SIZE.0, SIZE.1];
        let shown = sprite_box(&gpu, left);

        // Off the sprite: the mixed CPU frame, both outputs.
        let off = differences(
            &gpu,
            &cpu,
            whole(&gpu),
            hdr::TOLERANCE.into(),
            inside(shown),
        );
        assert_none(
            &off,
            "the mixed frame off the sprite differs from the CPU path",
        );

        // The sprite: the CPU frame with both outputs HDR.
        assert_eq!(
            journey.configure(&config(Some("yes"))),
            Vec::<String>::new()
        );
        journey.until_quiet(std::time::Duration::from_millis(100));
        let oracle = cpu_frame(journey);
        assert_sprite(&gpu, &oracle, left);
    });
}

stilra_journey::catalog!(HDR_POINTER);
