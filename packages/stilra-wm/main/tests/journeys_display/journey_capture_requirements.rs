//! Window capture keeps its own pixels and completion ordering without an output download.

#[path = "capture_requirements/client.rs"]
mod client;
#[path = "capture_requirements/sources.rs"]
mod sources;

use client::{Frame, Portal};
use std::time::Duration;
use stilra_journey::{
    Control, Journey, Meta, Options,
    compositor::{Painter, pattern, shows},
};
use stilra_trace::profile::Snapshot;

const CAPTURE_REQUIREMENTS: Meta = Meta {
    name: "capture_requirements",
    risk: "window-only capture downloads the output, loses source pixels or reports an old frame before GPU completion",
    doc: "docs/usage/capture.md#screen-sharing",
    paths: &[
        "packages/stilra-wm/main/src/capture",
        "packages/stilra-wm/main/tests/unit/handlers/capture/share",
        "packages/stilra-wm/commit-pixels/src/lazy.rs",
        "packages/stilra-wm/render/src/gpu_capture.rs",
        "packages/stilra-wm/gpu/src/capture.rs",
        "packages/stilra-wm/capture-model/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/capture-window/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/commit-pixels/src/lazy.rs",
        "packages/stilra-wm/capture-proto/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/main/tests/unit/capture",
        "packages/stilra-wm/state/src",
    ],
    replaces: "none (explicit window-only/output reader inventory and real portal slot pixels)",
    ..Meta::DEFAULT
};

const SIZE: (i32, i32) = (480, 320);

fn options() -> Options {
    Options {
        size: SIZE,
        config: "screenshare {\n border = no\n}\n".into(),
        ..Options::default()
    }
}

fn patterned(frame: &Frame, seed: u8, tolerance: u8) {
    assert_eq!(frame.crop, [0, 0, frame.size.0, frame.size.1]);
    for y in 0..frame.size.1 {
        for x in 0..frame.size.0 {
            let expected = pattern(x as i32, y as i32, seed);
            let [b, g, r, _] = expected.to_le_bytes();
            assert!(
                frame
                    .rgb(x, y)
                    .into_iter()
                    .zip([r, g, b])
                    .all(|(a, b)| a.abs_diff(b) <= tolerance),
                "pattern {seed} pixel ({x}, {y}): {:?} != {:?}",
                frame.rgb(x, y),
                [r, g, b]
            );
        }
    }
    assert!(
        frame.pts > 0,
        "a completed composition supplies the timestamp"
    );
}

fn scene_bytes(snapshot: &Snapshot) -> u64 {
    snapshot
        .samples()
        .iter()
        .filter(|s| s.name == "capture-readback")
        .map(|s| s.args[0])
        .sum()
}

fn no_scene_copy(snapshot: &Snapshot, phase: &str) {
    let bytes = scene_bytes(snapshot);
    let copies = snapshot
        .samples()
        .iter()
        .filter(|s| s.name == "capture-readback")
        .count();
    let plans = snapshot
        .samples()
        .iter()
        .filter(|s| s.name == "capture-plan")
        .count();
    eprintln!(
        "{phase}: scene_readback_bytes={bytes} capture_readbacks={copies} capture_plans={plans}"
    );
    assert_eq!(bytes, 0, "{phase} has no output pixel consumer");
    assert_eq!(copies, 0, "{phase} must not dispatch a scene download");
    assert_eq!(plans, 0, "{phase} must not allocate a scene download");
}

fn cards(journey: &mut Journey, portal: &mut Portal, stream: usize) {
    portal.session(stream).pause(1);
    portal.capture(journey, stream).solid([0x40; 3]);
    portal.assert_state_before_ready(stream, 1);
    portal.private(journey, true);
    portal.capture(journey, stream).solid([0x20; 3]);
    portal.assert_state_before_ready(stream, 2);
    portal.session(stream).pause(0);
    portal.private(journey, false);
    let lock = portal.lock(journey);
    portal.capture(journey, stream).solid([0; 3]);
    portal.assert_state_before_ready(stream, 2);
    lock.unlock_and_destroy();
    portal.settle(journey);
}

fn excluded(journey: &mut Journey, portal: &mut Portal, stream: usize) {
    let config = "animations {\n enabled = no\n}\n\
        theme {\n desktop-background = #112233\n}\n\
        screenshare {\n border = no\n exclude {\n app-id = \"source\"\n }\n}\n";
    assert_eq!(journey.configure(config), Vec::<String>::new());
    portal.capture(journey, stream).solid([0x11, 0x22, 0x33]);
    assert_eq!(journey.configure(&options().config), Vec::<String>::new());
}

#[test]
fn window_pixels_updates_privacy_lock_and_source_lifetime() {
    stilra_journey::run(&CAPTURE_REQUIREMENTS, options(), |journey| {
        let mut neighbour = Painter::open(journey, "neighbour", 9);
        let mut painter = Painter::open(journey, "source", 0);
        neighbour.settle(journey);
        let window = journey.window("source");
        let content = window.content.expect("source content");
        let neighbour_id = journey.window("neighbour").id;
        painter.paint(journey, 1);
        painter.until(journey, "the texture's new pattern", |j, _| {
            shows(&j.frame(), content, 1, 2) > 0.99
        });
        assert!(journey.composed_on_gpu(), "this case must exercise Vulkan");
        let stop = journey.record_profile();
        let mut portal = Portal::open(journey);
        let source = portal.window(window.id);
        let stream = portal.start(journey, &source, (content[2] as u32, content[3] as u32));
        let mut previous = portal.capture(journey, stream);
        patterned(&previous, 1, 0);

        for seed in 2..5 {
            // Painting settles at frozen time; advance before the new composition.
            journey.frames(1);
            neighbour.paint(journey, seed + 9);
            painter.paint(journey, seed);
            let frame = portal.capture(journey, stream);
            patterned(&frame, seed, 0);
            assert_eq!(frame.seq, previous.seq + 1);
            assert!(
                frame.pts > previous.pts,
                "new composed generation advances PTS"
            );
            previous = frame;
        }
        journey.advance(Duration::from_nanos(1));
        let snapshot = stop();
        no_scene_copy(&snapshot, "window-only");
        let requests: Vec<_> = snapshot
            .samples()
            .iter()
            .filter(|s| s.name == "texture-request")
            .collect();
        assert!(
            requests
                .iter()
                .any(|s| s.args[0] == u64::from(window.id) && s.args[3] == 2),
            "capturing the texture-only source still materializes its own pixels"
        );
        assert!(
            !requests
                .iter()
                .any(|s| s.args[0] == u64::from(neighbour_id) && s.args[3] == 7),
            "an unrelated SHM surface stays texture-only"
        );
        eprintln!(
            "window-only: source={} neighbour={} source_capture_requests={}",
            window.id,
            neighbour_id,
            requests
                .iter()
                .filter(|s| s.args[0] == u64::from(window.id) && s.args[3] == 2)
                .count()
        );

        let stop = journey.record_profile();
        cards(journey, &mut portal, stream);
        excluded(journey, &mut portal, stream);
        patterned(&portal.capture(journey, stream), 4, 0);
        portal.assert_state_before_ready(stream, 0);
        drop(painter);
        journey.until("the old source to close", |j| {
            j.windows().iter().all(|w| w.id != window.id)
        });
        portal.capture(journey, stream).solid([0x10; 3]);
        portal.assert_state_before_ready(stream, 3);
        let mut replacement = Painter::open(journey, "source", 7);
        neighbour.settle(journey);
        replacement.settle(journey);
        portal.capture(journey, stream).solid([0x10; 3]);
        let replacement_source = portal.window(journey.window("source").id);
        portal.session(stream).retarget(&replacement_source);
        patterned(&portal.capture(journey, stream), 7, 0);
        journey.advance(Duration::from_nanos(1));
        no_scene_copy(&stop(), "masked, locked, closed and retargeted windows");
    });
}

#[test]
fn idle_window_to_output_retarget_and_mixed_readers() {
    stilra_journey::run(&CAPTURE_REQUIREMENTS, options(), |journey| {
        let mut painter = Painter::open(journey, "source", 1);
        journey.key("Super+f");
        painter.settle(journey);
        journey.frames(2);
        let window = journey.window("source");
        assert_eq!(window.content, Some([0, 0, SIZE.0, SIZE.1]));
        let mut portal = Portal::open(journey);
        let source = portal.window(window.id);
        let size = (SIZE.0 as u32, SIZE.1 as u32);
        let stop = journey.record_profile();
        let first = portal.start(journey, &source, size);
        let second = portal.start(journey, &source, size);
        let window_frame = portal.capture(journey, first);
        patterned(&window_frame, 1, 0);
        patterned(&portal.capture(journey, second), 1, 0);
        journey.advance(Duration::from_nanos(1));
        no_scene_copy(&stop(), "two window readers");

        let stop = journey.record_profile();
        let output = portal.output();
        portal.session(first).retarget(&output);
        let output_frame = portal.capture(journey, first);
        patterned(&output_frame, 1, 2);
        assert_eq!(output_frame.seq, window_frame.seq + 1);
        assert!(output_frame.pts >= window_frame.pts);
        journey.frames(1);
        painter.paint(journey, 2);
        let changed = portal.capture(journey, first);
        patterned(&changed, 2, 2);
        patterned(&portal.capture(journey, second), 2, 0);
        assert!(changed.pts > output_frame.pts);
        journey.advance(Duration::from_nanos(1));
        let snapshot = stop();
        let bytes = scene_bytes(&snapshot);
        eprintln!("retarget/mixed: scene_readback_bytes={bytes}");
        assert!(
            bytes >= u64::from(size.0) * u64::from(size.1) * 4,
            "the first output reader initializes the complete scene"
        );
        assert!(journey.composed_on_gpu());

        portal.stop(journey, first);
        journey.frames(2);
        let stop = journey.record_profile();
        painter.paint(journey, 3);
        patterned(&portal.capture(journey, second), 3, 0);
        journey.advance(Duration::from_nanos(1));
        no_scene_copy(&stop(), "window-only after stopping output");
    });
}

stilra_journey::catalog!(CAPTURE_REQUIREMENTS);
