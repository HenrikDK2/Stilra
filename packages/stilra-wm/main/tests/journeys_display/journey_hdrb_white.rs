//! SDR white on an HDR output: the per-monitor state file and the white precedence
//! (`hdr_monitor`), and panel brightness easing that white (`hdr_brightness`).

#[path = "journey_hdrb_support/panel.rs"]
mod panel;

use panel::Panel;
use std::{path::PathBuf, time::Duration};
use stilra_journey::capture::{self, field};
use stilra_journey::{Control, Journey, Meta, Options};

const HDR_MONITOR: Meta = Meta {
    name: "hdr_monitor",
    risk: "the SDR white of an HDR output ignores the per-monitor state file, lets it beat the \
           config, or a corrupt state file breaks the white or is logged on every reload",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/ctl",
        "packages/stilra-wm/view-model/src/hdr_white.rs",
        "packages/stilra-wm/main/src/render/output_color.rs",
        "packages/stilra-wm/view-model/src/output_color.rs",
        "libs/platform/display",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/color-ops/src/output_color.rs",
    ],
    replaces: "python journey hdr_monitor.py hdr_monitor (case hdr-monitor; the reload \
               leaves the config file alone is moot: the fixture has no config file)",
    ..Meta::DEFAULT
};

const HDR_BRIGHTNESS: Meta = Meta {
    name: "hdr_brightness",
    risk: "panel brightness on an HDR output sets the wrong SDR white, jumps instead of \
           easing, signals MaxFALL during the drag or more than once, forgets the value, or \
           stores it in SDR mode",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/main/src/render/brightness_white.rs",
        "packages/stilra-wm/main/src/render/white_ease.rs",
        "packages/stilra-wm/main/src/render/color_control.rs",
        "packages/stilra-wm/view-model/src/color_control.rs",
        "packages/stilra-wm/view-model/src/white_ease.rs",
        "packages/stilra-wm/view-model/src/hdr_white.rs",
        "packages/stilra-wm/kms-heads/src/persist.rs",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/color-ops/src/brightness_white.rs",
        "packages/stilra-wm/color-ops/src/color_control.rs",
        "packages/stilra-wm/color-ops/src/white_ease.rs",
    ],
    replaces: "python journey hdr_brightness.py hdr_brightness (case hdr-brightness; the \
               preferred image description check stays in Python)",
    ..Meta::DEFAULT
};

/// One frame at the harness's 120 Hz.
const FRAME: Duration = Duration::from_nanos(8_333_333);
/// The white eases over 300 ms (white_ease.rs); at 120 Hz that is 36 frames.
const EASE_FRAMES: usize = 36;

fn options() -> Options {
    Options {
        size: (640, 400),
        ..Options::default()
    }
}

/// The case's compositor log: the fixture logs like a session, into its private state.
fn log() -> String {
    stilra_log::flush();
    let home = std::env::var_os("XDG_STATE_HOME").expect("case XDG_STATE_HOME");
    let dir = PathBuf::from(home).join("stilra/logs");
    let mut text = String::new();

    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        text += &std::fs::read_to_string(entry.path()).unwrap_or_default();
    }

    text
}

fn report(journey: &mut Journey, config: &str) -> String {
    assert_eq!(journey.configure(config), Vec::<String>::new());
    journey.ctl("report").expect("hdr report")
}

#[test]
fn hdr_monitor() {
    stilra_journey::run(&HDR_MONITOR, options(), |journey| {
        let _log = stilra_log::init_session("wm");
        let state = capture::monitor_state(capture::STL_ID);
        let hdr = capture::hdr_config(true, "");
        capture::install_edid(&capture::edid());

        let text = report(journey, &hdr);
        assert_eq!(field(&text, "monitor-id"), capture::STL_ID, "{text}");
        let absent = format!("{} (absent)", state.display());
        assert_eq!(field(&text, "state-file"), absent, "{text}");
        assert_eq!(field(&text, "state"), "", "{text}");
        let chain = "config=- state=- edid=400 default=200";
        assert_eq!(field(&text, "white-chain"), chain, "{text}");
        assert_eq!(field(&text, "white"), "400 nits (source edid)", "{text}");

        std::fs::create_dir_all(state.parent().unwrap()).unwrap();
        std::fs::write(&state, "white = 250\ngamut = native\n").unwrap();
        let text = report(journey, &hdr);
        assert_eq!(field(&text, "state-file"), state.display().to_string());
        assert_eq!(field(&text, "state"), "white = 250; gamut = native");
        let chain = "config=- state=250 edid=400 default=200";
        assert_eq!(field(&text, "white-chain"), chain, "the state file is read");
        assert_eq!(
            field(&text, "white"),
            "250 nits (source state)",
            "state beats EDID"
        );
        assert!(field(&text, "gamut").starts_with("native"), "{text}");

        let configured = capture::hdr_config(true, " reference-white = 300\n");
        let text = report(journey, &configured);
        assert_eq!(
            field(&text, "white"),
            "300 nits (source config)",
            "config wins"
        );
        assert_eq!(field(&text, "state"), "white = 250; gamut = native");

        // The default gamut is native; only the config selects sRGB, a state `srgb` does not.
        std::fs::write(&state, "white = 250\ngamut = srgb\n").unwrap();
        assert_eq!(field(&report(journey, &hdr), "gamut"), "native");
        let srgb = capture::hdr_config(true, " sdr-gamut = srgb\n");
        assert_eq!(field(&report(journey, &srgb), "gamut"), "srgb (config)");

        // A corrupt state file is ignored with one log line per file and process.
        std::fs::write(&state, "white = 250\ngarbage\n").unwrap();
        let warnings = || log().matches("ignoring state").count();
        let before = warnings();
        let text = report(journey, &hdr);
        assert_eq!(
            field(&text, "white"),
            "400 nits (source edid)",
            "corrupt state used"
        );
        assert_eq!(warnings(), before + 1, "a corrupt state file logs once");
        report(journey, &hdr);
        assert_eq!(warnings(), before + 1, "a corrupt state file logged again");

        std::fs::remove_file(&state).unwrap();
        let white = field(&report(journey, &hdr), "white").to_owned();
        assert_eq!(white, "400 nits (source edid)");
    });
}

/// `(nits, source)` of `hdr status`.
fn white(journey: &mut Journey) -> (u16, String) {
    let status = journey.ctl("hdr status").expect("hdr status");
    let (before, after) = status.split_once(" nits (source ").expect("a white");
    let nits = before.rsplit(|c: char| !c.is_ascii_digit()).next().unwrap();
    let source = after.split(|c: char| !c.is_alphanumeric()).next().unwrap();

    (nits.parse().unwrap(), source.to_owned())
}

/// Highest code of the white window's centre: the PQ code of the SDR white.
fn code(journey: &mut Journey) -> u16 {
    let [x, y, w, h] = journey.content("swatch");
    let codes = journey.codes();
    let area = [(x + w / 2) as usize - 4, (y + h / 2) as usize - 4, 8, 8];

    codes.area(area).iter().flatten().copied().max().unwrap()
}

fn signals() -> usize {
    log().matches("MaxFALL signal").count()
}

/// A slider drag: `steps` 50 ms apart, then frames until the ease ends. Returns the white
/// of every frame. Asserts the frame-paced linear ease, codes following the white, and
/// exactly one MaxFALL signal after the drag with the final white.
fn drag(journey: &mut Journey, panel: &mut Panel, steps: &[u32], want: u16) -> Vec<u16> {
    let before = signals();
    let mut whites = vec![white(journey).0];
    let mut last = 0;

    for &percent in steps {
        last = whites.len();
        panel.brightness(journey, percent);

        for _ in 0..6 {
            journey.advance(FRAME);
            whites.push(white(journey).0);
        }
    }

    assert_eq!(signals(), before, "MaxFALL re-committed during the drag");

    for _ in 0..EASE_FRAMES + 2 {
        if signals() > before {
            break;
        }

        journey.advance(FRAME);
        let shown = white(journey).0;
        let got = code(journey);
        let want_code = capture::pq_code(f64::from(shown));
        assert!(
            got.abs_diff(want_code) <= 1,
            "white {shown}: code {got}, want {want_code}"
        );
        whites.push(shown);
    }

    assert_eq!(
        signals(),
        before + 1,
        "MaxFALL is signalled exactly once: {whites:?}"
    );
    let line = format!("MaxFALL signal {want} nits");
    assert!(log().contains(&line), "{line} missing: whites {whites:?}");
    assert_eq!(
        white(journey).0,
        want,
        "the ease ends at the requested white"
    );
    let target = capture::pq_code(f64::from(want));
    assert!(
        code(journey).abs_diff(target) <= 1,
        "white window code after the ease"
    );

    // From the last request on, the white is the linear 300 ms ease from where it was,
    // sampled at frame times: frame k lies between the ideal whites of k-1 and k frames
    // (the frame time trails the request by less than a frame), and it ends at 36-37.
    let tail = &whites[last - 1..];
    let (from, to) = (f64::from(tail[0]), f64::from(want));
    let ideal = |k: usize| (from + (to - from) * (k as f64 / EASE_FRAMES as f64).min(1.)).round();

    for (k, &shown) in tail.iter().enumerate().skip(1) {
        let (a, b) = (ideal(k - 1), ideal(k));
        let shown = f64::from(shown);
        assert!(
            a.min(b) <= shown && shown <= a.max(b),
            "frame {k} of the ease shows {shown}, not between {a} and {b}: {tail:?}"
        );
    }

    let frames = tail.len() - 1;
    assert!(
        (EASE_FRAMES..=EASE_FRAMES + 1).contains(&frames),
        "the ease took {frames} frames, not 300 ms: {tail:?}"
    );

    whites
}

#[test]
fn hdr_brightness() {
    stilra_journey::run(&HDR_BRIGHTNESS, options(), |journey| {
        let _log = stilra_log::init_session("wm");
        let exe = std::env::current_exe().unwrap();
        let exe = exe.to_string_lossy();
        let allow = format!("app {exe} {{\n panel-control = allow\n}}\n");
        let hdr = capture::hdr_config(true, "") + &allow;
        let state = capture::monitor_state(capture::SAM_ID);
        capture::install_edid(&capture::g9_edid());
        assert_eq!(journey.configure(&hdr), Vec::<String>::new());
        assert_eq!(
            white(journey),
            (400, "edid".into()),
            "the white starts at the EDID"
        );

        let client = journey.add_client();
        journey.client(client).create_window("swatch", 0xff_ff_ff);
        journey.until("the white window to map", |j| !j.windows().is_empty());
        let mut panel = Panel::connect(journey);
        assert!(
            code(journey).abs_diff(capture::pq_code(400.)) <= 1,
            "400 nit white"
        );

        // G9 range 60..350: white = 350 x percent / 100.
        drag(journey, &mut panel, &[60, 50], 175);
        let up = drag(journey, &mut panel, &[60, 70, 80, 90], 315);
        let distinct: std::collections::BTreeSet<_> = up.iter().collect();
        assert!(distinct.len() > EASE_FRAMES / 2, "no eased samples: {up:?}");
        let body = std::fs::read_to_string(&state).expect("the white is stored");
        assert!(
            body.contains("white = 315") && body.contains("brightness = 90"),
            "{body}"
        );
        drag(journey, &mut panel, &[80, 60, 50], 175);
        let body = std::fs::read_to_string(&state).unwrap();
        assert!(body.contains("brightness = 50"), "{body}");
        drag(journey, &mut panel, &[90], 315);

        // The value survives a reload. As in Python (leaving the config edit restores the
        // SDR config), HDR goes off first: a reload whose white equals the eased white
        // keeps the description and with it the stale source `config`.
        assert_eq!(
            journey.configure(&(capture::hdr_config(false, "") + &allow)),
            Vec::<String>::new()
        );
        assert_eq!(journey.configure(&hdr), Vec::<String>::new());
        assert_eq!(
            white(journey),
            (315, "state".into()),
            "the stored white wins"
        );

        // SDR: the request keeps its meaning and stores nothing.
        std::fs::remove_file(&state).unwrap();
        let before = signals();
        assert_eq!(
            journey.configure(&(capture::hdr_config(false, "") + &allow)),
            Vec::<String>::new()
        );
        journey.frames(2);
        let [x, y, w, h] = journey.content("swatch");
        let lit = journey
            .codes()
            .at((x + w / 2) as usize, (y + h / 2) as usize);
        assert_eq!(lit, [255; 3], "SDR white window before the request");
        panel.brightness(journey, 50);
        journey.frames(EASE_FRAMES as u32 + 6);
        assert_eq!(signals(), before, "SDR brightness must not signal MaxFALL");
        assert!(!state.exists(), "SDR brightness must not write a state");
        let dimmed = journey
            .codes()
            .at((x + w / 2) as usize, (y + h / 2) as usize);
        assert!(dimmed[0] < 255, "SDR brightness dims the frame: {dimmed:?}");
    });
}

stilra_journey::catalog!(HDR_MONITOR, HDR_BRIGHTNESS);
