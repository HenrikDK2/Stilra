//! Captures with one HDR output beside an SDR one: output captures of both outputs and
//! a window share's display-only indicator. Vulkan composes every frame, and the
//! captured buffers and the displayed frame match the CPU path's.

use stilra_journey::{
    BUTTON_LEFT, Clock, Codes, Control, Input, Journey, KEY_LEFTMETA, Meta, Options, hdr,
};

const HDR_CAPTURE: Meta = Meta {
    name: "hdr_capture",
    risk: "with one HDR and one SDR output a frame capture or a share indicator sends the \
           frame to the CPU path, or the Vulkan frame differs from it: captured buffers \
           with the other output's encoding, the indicator missing on one output or \
           leaking into the captured pixels",
    doc: "docs/behavior/behavior-display.md#hdr",
    paths: &["packages/wm/wm/src/render", "packages/wm/wm/src/capture"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/suite.py SOFTWARE_CASES hdr-parity (captures of mixed HDR \
               and SDR outputs ran only on the software renderer)",
};

/// Each output; WM-1 (HDR) is left of WM-2 (SDR).
const SIZE: (i32, i32) = (480, 320);
const BACKGROUND: [u8; 3] = [46, 46, 46];
const LEFT: [u8; 3] = [200, 40, 90];
const RIGHT: [u8; 3] = [40, 160, 220];

fn config() -> String {
    let [r, g, b] = BACKGROUND;
    let outputs = "output WM-1 {\n hdr = yes\n}\noutput WM-2 {\n hdr = no\n}\n";
    let theme = format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n");
    let share = "screenshare {\n direct = allow\n}\n";

    hdr::config(
        None,
        " sdr-gamut = native\n",
        &format!("{outputs}{theme}{share}"),
    )
}

fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Pixels where `gpu` and `cpu` differ by more than `tolerance` per channel, as
/// `index: gpu vs cpu`; `stride` channels per pixel, pixels `skip` names left out.
fn differences<T: Copy + Into<u32> + std::fmt::Debug>(
    (gpu, cpu): (&[T], &[T]),
    stride: usize,
    tolerance: u32,
    skip: &dyn Fn(usize) -> bool,
) -> Vec<String> {
    assert_eq!(gpu.len(), cpu.len(), "buffer sizes");
    let far = |(a, b): (&T, &T)| (*a).into().abs_diff((*b).into()) > tolerance;

    gpu.chunks(stride)
        .zip(cpu.chunks(stride))
        .enumerate()
        .filter(|(index, (a, b))| !skip(*index) && a.iter().zip(b.iter()).any(far))
        .map(|(index, (a, b))| format!("{index}: {a:?} vs {b:?}"))
        .collect()
}

fn assert_same<T: Copy + Into<u32> + std::fmt::Debug>(
    what: &str,
    (gpu, cpu): (&[T], &[T]),
    stride: usize,
    tolerance: u32,
    skip: &dyn Fn(usize) -> bool,
) {
    let off = differences((gpu, cpu), stride, tolerance, skip);
    assert!(
        off.is_empty(),
        "{what}: {} pixels differ from the CPU path, first {:?}",
        off.len(),
        &off[..off.len().min(6)]
    );
}

const NONE: &dyn Fn(usize) -> bool = &|_| false;

fn codes(frame: &Codes) -> Vec<u16> {
    frame.rgb.iter().flatten().copied().collect()
}

/// A tiled window on WM-1 and a floating one straddling WM-1 and WM-2.
fn windows(journey: &mut Journey) {
    journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
    assert_eq!(journey.configure(&config()), Vec::<String>::new());
    let client = journey.add_client();
    journey.client(client).create_window("left", rgb(LEFT));
    journey.until("the left window to map", |j| j.windows().len() == 1);
    journey.client(client).create_window("right", rgb(RIGHT));
    journey.until("the right window to map", |j| j.windows().len() == 2);
    float_across(journey, "right");
}

/// Super+T floats the focused window `app_id`, Super+drag moves it across WM-1/WM-2.
fn float_across(journey: &mut Journey, app_id: &str) {
    journey.key("Super+t");
    journey.until("Super+T to float the window", |j| j.window(app_id).floating);
    let [left, top, width, height] = journey.window(app_id).rect.expect("laid out");
    let (x, y) = (left + width / 2, top + height / 2);
    let dx = SIZE.0 + SIZE.0 / 2 - x;
    let to = |x: i32| Input::PointerTo {
        x: f64::from(x),
        y: f64::from(y),
    };

    let press = |down| Input::Button {
        code: BUTTON_LEFT,
        down,
    };

    journey.send_key(KEY_LEFTMETA, true);
    journey.input(to(x));
    journey.input(press(true));

    for step in 1..=8 {
        journey.input(to(x + dx * step / 8));
        journey.frames(1);
    }

    journey.input(press(false));
    journey.send_key(KEY_LEFTMETA, false);
    journey.frames(4);
    let [x, _, w, _] = journey.window(app_id).rect.expect("laid out");
    assert!(
        x + 40 < SIZE.0 && x + w - 40 > SIZE.0,
        "{app_id} straddles WM-1 and WM-2: {x}+{w}"
    );
}

/// Sends `command` to capture client `app` and waits for capture number `seq`.
fn capture(journey: &mut Journey, app: usize, command: &str, seq: u32) {
    journey.app(app).send(command);
    let done = format!("captured {seq} ");
    journey.until(&format!("capture {seq} of {app}"), |j| {
        j.app(app).log().contains(&done)
    });
}

/// What a capture wrote: `path` read once the capture finished.
fn read(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[test]
fn hdr_capture_mixed() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    };

    stilra_journey::run(&HDR_CAPTURE, options, |journey| {
        windows(journey);
        let dir = journey.root().to_path_buf();
        let (hdr_out, sdr_out) = (dir.join("hdr.raw"), dir.join("sdr.raw"));
        let hdr_args = ["screencopy-hdr", hdr_out.to_str().expect("utf-8")];
        let sdr_args = ["screencopy-shm", sdr_out.to_str().expect("utf-8")];
        let hdr_app = journey.flow_piped(&hdr_args, &[("WM_TEST_CAPTURE_OUTPUT", "0")]);
        let sdr_app = journey.flow_piped(&sdr_args, &[("WM_TEST_CAPTURE_OUTPUT", "1")]);
        journey.until("both captures to start", |j| {
            j.app(hdr_app).log().contains("capture ready")
                && j.app(sdr_app).log().contains("capture ready")
        });

        capture(journey, hdr_app, "c", 1);
        capture(journey, sdr_app, "c", 1);
        assert!(
            journey.composed_on_gpu(),
            "the mixed HDR/SDR frame under a frame capture was composed by the CPU path, \
             not Vulkan"
        );
        let shown = journey.codes();
        let (pq_vulkan, srgb_vulkan) = (read(&hdr_out), read(&sdr_out));

        journey.compose_on_cpu(true);
        journey.frames(2);
        capture(journey, hdr_app, "c", 2);
        capture(journey, sdr_app, "c", 2);
        assert!(
            !journey.composed_on_gpu(),
            "the oracle frame is the CPU path's"
        );
        let oracle = journey.codes();
        let (pq_oracle, srgb_oracle) = (read(&hdr_out), read(&sdr_out));
        journey.compose_on_cpu(false);

        let words = |bytes: &[u8]| -> Vec<u16> {
            let pairs = bytes.as_chunks::<2>().0.iter();
            pairs.map(|pair| u16::from_le_bytes(*pair)).collect()
        };

        let tolerance = u32::from(hdr::TOLERANCE);
        let (pq_vulkan, pq_oracle) = (words(&pq_vulkan), words(&pq_oracle));
        assert_same("WM-1 capture", (&pq_vulkan, &pq_oracle), 3, tolerance, NONE);
        assert_same("WM-2 capture", (&srgb_vulkan, &srgb_oracle), 3, 0, NONE);
        let (shown, oracle) = (codes(&shown), codes(&oracle));
        assert_same("shown frame", (&shown, &oracle), 3, tolerance, NONE);
        // The captures hold the windows, not a blank buffer.
        let window = hdr::encode(LEFT, true, hdr::WHITE).map(u32::from);
        let found = pq_vulkan.chunks(3).any(|code| {
            code.iter()
                .zip(window)
                .all(|(&c, w)| u32::from(c).abs_diff(w) <= tolerance)
        });
        assert!(found, "WM-1 capture shows the left window as PQ {window:?}");
        let right = [RIGHT[0], RIGHT[1], RIGHT[2]];
        assert!(
            srgb_vulkan.chunks(3).any(|rgb| rgb == right),
            "WM-2 capture shows the right window as {right:?}"
        );
    });
}

#[test]
fn hdr_indicator_mixed() {
    let options = Options {
        size: SIZE,
        outputs: 2,
        ..Options::default()
    };

    stilra_journey::run(&HDR_CAPTURE, options, |journey| {
        windows(journey);

        // Window shares ring their window on the display only; one per output.
        for app_id in ["left", "right"] {
            let out = journey.root().join(format!("{app_id}.raw"));
            let args = ["capture-window", out.to_str().expect("utf-8"), app_id];
            let app = journey.flow_piped(&args, &[]);
            journey.until("the window capture to start", |j| {
                j.app(app).log().contains("capture ready")
            });
            // A second request continues the capture: the share and its ring start.
            // It completes only on new window damage, so it stays pending.
            capture(journey, app, "f", 1);
            journey.app(app).send("f");
            journey.until("the second capture request", |j| {
                j.app(app).log().matches("capture requested").count() == 2
            });
        }

        // Draws the frame the ring changed (the share starts after the first copy).
        journey.compose_on_cpu(false);
        assert!(
            journey.composed_on_gpu(),
            "the mixed HDR/SDR frame with a share indicator was composed by the CPU path, \
             not Vulkan"
        );
        let shown = journey.codes();
        journey.compose_on_cpu(true);
        journey.frames(2);
        assert!(
            !journey.composed_on_gpu(),
            "the oracle frame is the CPU path's"
        );
        let oracle = journey.codes();
        journey.compose_on_cpu(false);

        let tolerance = u32::from(hdr::TOLERANCE);
        let (width, height) = (SIZE.0 as usize, SIZE.1 as usize);
        // CPU-path defect, not compared: while a share ring shows, the CPU path leaves
        // WM-1's 2-pixel desktop margin unconverted (code 0); it must show the
        // background as PQ, which the Vulkan frame is held to instead.
        let margin = |index: usize| {
            let (x, y) = (index % (2 * width), index / (2 * width));
            x < width && (x < 2 || x >= width - 2 || y < 2 || y >= height - 2)
        };

        let background = hdr::encode(BACKGROUND, true, hdr::WHITE);

        for (x, y) in [
            (0, 0),
            (1, height / 2),
            (width - 1, height - 1),
            (width / 2, 1),
        ] {
            let got = shown.at(x, y);
            let near = got.iter().zip(background).all(|(g, b)| g.abs_diff(b) <= 1);
            assert!(
                near,
                "WM-1 margin at ({x}, {y}): {got:?}, want {background:?}"
            );
        }

        let (vulkan_codes, oracle_codes) = (codes(&shown), codes(&oracle));
        assert_same(
            "shown frame",
            (&vulkan_codes, &oracle_codes),
            3,
            tolerance,
            &margin,
        );

        // The ring shows on both outputs: the top edge of each window holds codes that
        // are neither the window's nor the background's.
        let ring = |x: usize, rect: [i32; 4], plain: [[u16; 3]; 2]| {
            (rect[1].max(0) as usize..(rect[1] + 8) as usize)
                .any(|y| !plain.contains(&shown.at(x, y)))
        };

        let wide = |color: [u8; 3]| color.map(|c| u16::from(c) * 4 + (u16::from(c) >> 6));
        let left = journey.window("left").rect.expect("laid out");
        let pq_left = hdr::encode(LEFT, true, hdr::WHITE);
        assert!(
            ring(width / 2, left, [pq_left, background]),
            "the share ring shows around the left window on WM-1"
        );
        let right = journey.window("right").rect.expect("laid out");
        assert!(
            ring(width + 40, right, [wide(RIGHT), wide(BACKGROUND)]),
            "the share ring shows around the right window on WM-2"
        );
    });
}

stilra_journey::catalog!(HDR_CAPTURE);
