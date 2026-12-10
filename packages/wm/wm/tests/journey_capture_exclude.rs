//! A frame capture with screenshare exclusions, on one output in HDR and in SDR
//! mode: Vulkan composes every frame, the excluded window shows on the display
//! but the capture shows what lies under it, and the captured buffer and the
//! shown frame match the CPU path's.

use stilra_journey::{Clock, Codes, Control, Journey, Meta, Options, hdr};

const CAPTURE_EXCLUDE: Meta = Meta {
    name: "capture_exclude",
    risk: "a frame capture that hides excluded content sends the frame to the CPU path, \
           or the Vulkan capture differs from it: the excluded window leaking into the \
           captured buffer, or the wrong pixels restored under it",
    doc: "docs/behavior/behavior-capture.md#configuration",
    paths: &[
        "packages/wm/wm/src/render",
        "packages/wm/wm/src/capture",
        "libs/platform/sys/src/vk",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "none (exclusions under a frame capture ran only on the software renderer)",
};

const SIZE: (i32, i32) = (480, 320);
const BACKGROUND: [u8; 3] = [46, 46, 46];
const SHOWN: [u8; 3] = [200, 40, 90];
const SECRET: [u8; 3] = [30, 160, 220];

fn config(hdr_mode: &str) -> String {
    let [r, g, b] = BACKGROUND;
    let theme = format!("theme {{\n desktop-background = #{r:02x}{g:02x}{b:02x}\n}}\n");
    let share = "screenshare {\n direct = allow\n exclude {\n  app-id = \"secret\"\n }\n}\n";

    hdr::config(
        Some(hdr_mode),
        " sdr-gamut = native\n",
        &format!("{theme}{share}"),
    )
}

fn rgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// Sends a capture request to client `app` and waits for capture number `seq`.
fn capture(journey: &mut Journey, app: usize, seq: u32) {
    journey.app(app).send("c");
    let done = format!("captured {seq} ");
    journey.until(&format!("capture {seq}"), |j| {
        j.app(app).log().contains(&done)
    });
}

fn codes(frame: &Codes) -> Vec<u16> {
    frame.rgb.iter().flatten().copied().collect()
}

/// Pixels where `gpu` and `cpu` differ by more than `tolerance`, as `index: a vs b`.
fn differing<T: Copy + Into<u32> + std::fmt::Debug>(
    (gpu, cpu): (&[T], &[T]),
    tolerance: u32,
) -> Vec<String> {
    assert_eq!(gpu.len(), cpu.len(), "sizes");
    gpu.chunks(3)
        .zip(cpu.chunks(3))
        .enumerate()
        .filter(|(_, (got, want))| {
            got.iter()
                .zip(want.iter())
                .any(|(got, want)| (*got).into().abs_diff((*want).into()) > tolerance)
        })
        .map(|(index, (got, want))| format!("{index}: {got:?} vs {want:?}"))
        .collect()
}

fn excluded(hdr_mode: &str) {
    let options = Options {
        size: SIZE,
        ..Options::default()
    };

    stilra_journey::run(&CAPTURE_EXCLUDE, options, |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        assert_eq!(journey.configure(&config(hdr_mode)), Vec::<String>::new());
        let client = journey.add_client();
        journey.client(client).create_window("shown", rgb(SHOWN));
        journey.client(client).create_window("secret", rgb(SECRET));
        journey.until("both windows to map", |j| j.windows().len() == 2);

        let out = journey.root().join("capture.raw");
        let path = out.to_str().expect("utf-8").to_owned();
        let app = journey.flow_piped(
            &["screencopy-shm", &path],
            &[("WM_TEST_CAPTURE_OUTPUT", "0")],
        );
        journey.until("the capture to start", |j| {
            j.app(app).log().contains("capture ready")
        });
        journey.frames(2);
        capture(journey, app, 1);
        assert!(
            journey.composed_on_gpu(),
            "the frame under a capture with exclusions was composed by the CPU path, not Vulkan"
        );
        let shown = journey.codes();
        let captured = std::fs::read(&out).expect("read the capture");

        journey.compose_on_cpu(true);
        journey.frames(2);
        capture(journey, app, 2);
        assert!(
            !journey.composed_on_gpu(),
            "the oracle frame is the CPU path's"
        );
        let oracle = journey.codes();
        let oracle_capture = std::fs::read(&out).expect("read the capture");
        journey.compose_on_cpu(false);

        let off = differing((&captured, &oracle_capture), 0);
        assert!(
            off.is_empty(),
            "capture: {} pixels differ from the CPU path, first {:?}",
            off.len(),
            &off[..off.len().min(6)]
        );

        let tolerance = u32::from(hdr::TOLERANCE);
        let off = differing((&codes(&shown), &codes(&oracle)), tolerance);
        assert!(
            off.is_empty(),
            "shown frame: {} pixels differ from the CPU path, first {:?}",
            off.len(),
            &off[..off.len().min(6)]
        );

        let center = |name: &str| {
            let rect = journey.window(name).rect.expect("laid out");
            (
                (rect[0] + rect[2] / 2) as usize,
                (rect[1] + rect[3] / 2) as usize,
            )
        };

        let pixel = |(x, y): (usize, usize)| {
            let index = (y * SIZE.0 as usize + x) * 3;
            [captured[index], captured[index + 1], captured[index + 2]]
        };

        let (secret, visible) = (center("secret"), center("shown"));
        assert_eq!(pixel(visible), SHOWN, "the capture shows the other window");
        assert_ne!(
            pixel(secret),
            SECRET,
            "the capture hides the excluded window"
        );
        assert_ne!(
            shown.at(secret.0, secret.1),
            shown.at(visible.0, visible.1),
            "the display shows the excluded window"
        );
    });
}

#[test]
fn hdr_capture_exclude() {
    excluded("yes");
}

#[test]
fn sdr_capture_exclude() {
    excluded("no");
}

stilra_journey::catalog!(CAPTURE_EXCLUDE);
