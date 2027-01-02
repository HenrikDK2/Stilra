//! `hdr = auto`: SDR signalling until a visible surface has HDR content, HDR while it
//! is visible, SDR again exactly one hold (5 s) after it is gone; a gap shorter than
//! the hold never switches. `stilra hdr auto|on|off` override the config at runtime.

use std::time::Duration;
use stilra_journey::{Control, Journey, Meta, Options, hdr};

const HDR_AUTO: Meta = Meta {
    name: "hdr_auto",
    risk: "`hdr = auto` engages for SDR windows, misses visible PQ content, drops HDR before \
           or long after the 5 s hold (flicker on brief gaps), or ignores a runtime \
           `stilra hdr auto|on|off`",
    doc: "docs/usage/display.md#hdr",
    paths: &[
        "packages/stilra-wm/backend-display/src/hdr_auto.rs",
        "packages/stilra-wm/kms-plan/src/plan/hdr",
        "packages/stilra-wm/main/src/render/hdr_surface.rs",
        "packages/stilra-wm/hdr/src",
        "packages/stilra-wm/main/src/ctl",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/commit-pixels/src/hdr_import.rs",
        "packages/stilra-wm/scene/src/pixels.rs",
    ],
    replaces: "python journey hdr_auto.py auto and runtime (case hdr-auto); content leaves \
               by a workspace switch instead of a client exit, `stilra` CLI replaced by the \
               control line protocol",
    ..Meta::DEFAULT
};

/// The compositor's hold after the last HDR content left (plan/hdr/auto.rs).
const HOLD: Duration = Duration::from_secs(5);
/// One frame at the harness's 120 Hz: the hold ends on the first wakeup after it.
const FRAME: Duration = Duration::from_micros(8_334);
const SDR_IDLE: &str = "hdr-mode=auto: sdr (no hdr content)";
const HDR_SEEN: &str = "hdr-mode=auto: hdr (hdr content visible)";

fn stays_hdr(journey: &mut Journey, span: Duration, what: &str) {
    let step = Duration::from_millis(250);
    let mut gone = Duration::ZERO;

    while gone < span {
        journey.advance(step);
        gone += step;
        let status = journey.hdr_status();
        assert!(
            status.contains("mode=HDR"),
            "{what}: left HDR after {gone:?}: {status}"
        );
    }
}

fn hdr_now(journey: &mut Journey) -> bool {
    journey.hdr_status().contains("mode=HDR")
}

/// Leaves the PQ content: SDR exactly one hold later (within one frame).
fn hold(journey: &mut Journey) {
    journey.key("Super+2");
    let held = journey.hdr_status();
    assert!(
        held.contains("mode=HDR") && held.contains("holding"),
        "no hold: {held}"
    );
    journey.advance(HOLD - 2 * FRAME);
    assert!(hdr_now(journey), "left HDR before the 5 s hold ended");
    journey.advance(3 * FRAME);
    let status = journey.hdr_status();
    assert!(
        status.contains("mode=SDR"),
        "still HDR after the hold: {status}"
    );
    assert!(status.contains(SDR_IDLE), "{status}");
    assert!(!journey.signals_hdr(), "status SDR but frames still PQ");
}

fn auto(journey: &mut Journey) {
    let idle = journey.hdr_status();
    assert!(
        idle.contains("mode=SDR") && idle.contains(SDR_IDLE),
        "{idle}"
    );

    journey.flow(&["color-swatch-none", "255", "255", "255"]);
    journey.until("the SDR window to map", |j| j.windows().len() == 1);
    journey.advance(Duration::from_secs(2));
    let status = journey.hdr_status();
    assert!(
        status.contains(SDR_IDLE),
        "an SDR window engaged HDR: {status}"
    );

    journey.flow(&["color-levels", "520", "769"]);
    journey.until("the PQ client to engage HDR", hdr_now);
    let engaged = journey.hdr_status();
    assert!(engaged.contains(HDR_SEEN), "{engaged}");
    journey.until_codes("the 100 nit patch in the frame", |codes| {
        hdr::find(codes, [520; 3], 1, 8).is_some()
    });
    stays_hdr(journey, Duration::from_secs(2), "PQ client visible");
    hold(journey);

    journey.key("Super+1");
    journey.until("the PQ client to engage HDR again", hdr_now);

    // A gap shorter than the hold keeps HDR signalling in every frame: no flicker.
    journey.key("Super+2");

    for _ in 0..180 {
        journey.frames(1);
        assert!(journey.signals_hdr(), "a 1.5 s gap left HDR signalling");
    }

    journey.key("Super+1");
    stays_hdr(
        journey,
        Duration::from_secs(1),
        "PQ client back inside the hold",
    );
    hold(journey);
    journey.key("Super+1");
}

fn runtime(journey: &mut Journey) {
    let status = journey.hdr_status();
    assert!(
        status.contains("hdr-mode=off") && status.contains("mode=SDR"),
        "{status}"
    );
    journey.advance(Duration::from_secs(2));
    assert!(!hdr_now(journey), "hdr = off engaged with a PQ client");

    let auto = journey.hdr("auto").expect("hdr auto");
    assert!(auto.contains("hdr-mode=auto"), "{auto}");
    journey.until("runtime auto to engage on PQ content", hdr_now);

    let off = journey.hdr("off").expect("hdr off");
    assert!(off.contains("mode=SDR"), "{off}");
    journey.advance(Duration::from_secs(2));
    assert!(
        !hdr_now(journey),
        "runtime off with a PQ client went back to HDR"
    );

    journey.key("Super+2");
    let on = journey.hdr("on").expect("hdr on");
    assert!(on.contains("mode=HDR"), "{on}");
    assert!(
        on.contains("hdr-mode=on") && on.contains("override=runtime"),
        "{on}"
    );
    stays_hdr(
        journey,
        Duration::from_secs(7),
        "runtime on without content",
    );
}

#[test]
fn hdr_auto() {
    stilra_journey::run(&HDR_AUTO, Options::default(), |journey| {
        journey.fixture_edid(&hdr::edid(&hdr::PRIMARIES));
        journey.configure(&hdr::config(Some("auto"), "", ""));
        untouched(journey, auto);
        journey.configure(&hdr::config(Some("off"), "", ""));
        untouched(journey, runtime);
    });
}

/// Runs `phase` and checks it left the user config byte for byte.
fn untouched(journey: &mut Journey, phase: fn(&mut Journey)) {
    let read = || std::fs::read(stilra_journey::testing::Fixture::config_path()).expect("config");
    let before = read();
    phase(journey);
    assert!(read() == before, "HDR switching rewrote the config");
}

stilra_journey::catalog!(HDR_AUTO);
