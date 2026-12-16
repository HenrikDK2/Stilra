//! Real source trees and sampled dma-bufs, including their asynchronous completion.

use super::*;

fn dma_pattern(frame: &Frame, inverted: bool) {
    assert_eq!(frame.size, (320, 240));
    assert_eq!(frame.crop, [0, 0, 320, 240]);
    for y in 0..240_u32 {
        for x in 0..320_u32 {
            let mut expected = [(x / 3 + y * 2) as u8, y as u8, x as u8];
            if inverted && x < 160 && y < 120 {
                expected.iter_mut().for_each(|channel| *channel = !*channel);
            }
            assert_eq!(frame.rgb(x, y), expected, "dma-buf pixel ({x}, {y})");
        }
    }
    assert!(frame.pts > 0);
}

#[test]
fn sampled_dma_source_waits_for_its_readback_without_downloading_the_output() {
    // Lavapipe exports LINEAR dma-bufs through udmabuf; CI loads the module.
    if !stilra_journey::needs(
        "sampled_dma_source",
        "udmabuf",
        stilra_test::needs::check::openable("/dev/udmabuf"),
    ) {
        return;
    }

    stilra_journey::run_with_env(
        &CAPTURE_REQUIREMENTS,
        options(),
        &[("WM_COPY_FLOW_NODE", "0")],
        |journey| {
            let _neighbour = Painter::open(journey, "neighbour", 9);
            let stop = journey.record_profile();
            let app = journey.flow_piped(&["160", "dma-gpu-sampled-linear", "gpu-source"], &[]);
            journey.until("a sampled LINEAR dma-buf producer", |j| {
                j.app(app).log().contains("gpu ready")
            });
            // Missing native DMA-BUF export or readback support must fail this case.
            assert!(!journey.app(app).log().contains("gpu skip"));
            journey.app(app).send("");
            journey.until("the first sampled dma-buf", |j| {
                j.app(app).log().contains("gpu frame")
            });
            let id = journey.window("gpu-source").id;
            journey.advance(Duration::from_nanos(1));
            assert!(
                stop()
                    .samples()
                    .iter()
                    .any(|s| s.name == "surface-zero-copy" && s.args[0] == u64::from(id)),
                "the source must be sampled on Vulkan before capture starts"
            );
            assert!(journey.composed_on_gpu());

            let stop = journey.record_profile();
            let mut portal = Portal::open(journey);
            let source = portal.window(id);
            let stream = portal.start(journey, &source, (320, 240));
            let mut previous = portal.capture(journey, stream);
            dma_pattern(&previous, false);
            for generation in 2..=3 {
                journey.until("the next queued dma-buf", |j| {
                    j.app(app).log().matches("gpu ready").count() >= generation
                });
                portal.arm(stream);
                journey.app(app).send("");
                journey.until("the dma-buf commit's frame callback", |j| {
                    j.app(app).log().matches("gpu frame").count() >= generation
                });
                let frame = portal.receive(journey, stream);
                dma_pattern(&frame, generation == 2);
                assert_eq!(frame.seq, previous.seq + 1);
                assert!(frame.pts >= previous.pts);
                previous = frame;
            }
            journey.advance(Duration::from_nanos(1));
            let snapshot = stop();
            assert!(
                snapshot
                    .samples()
                    .iter()
                    .any(|s| s.name == "dmabuf-lease-import" && s.args[0] == u64::from(id)),
                "the captured source must execute its asynchronous lease import"
            );
            assert!(
                snapshot.samples().iter().any(|sample| {
                    sample.name == "surface-readback"
                        && sample.args[0] == u64::from(id)
                        && sample.args[2] == 0
                        && sample.args[3] == 1
                }),
                "the LINEAR source must complete GPU readback without a CPU mapping"
            );
            no_scene_copy(&snapshot, "sampled dma window");
        },
    );
}

fn composite(frame: &Frame, patched: bool) {
    assert_eq!(frame.size, (320, 240));
    for y in 0..240 {
        for x in 0..320 {
            let color = if (8..40).contains(&x) && (8..40).contains(&y) {
                220
            } else if patched && (64..80).contains(&x) && (48..64).contains(&y) {
                77
            } else {
                31
            };
            assert_eq!(frame.rgb(x, y), [color; 3], "tree pixel ({x}, {y})");
        }
    }
}

#[test]
fn hidden_surface_tree_keeps_its_pixels_and_paces_callbacks_after_delivery() {
    stilra_journey::run(&CAPTURE_REQUIREMENTS, options(), |journey| {
        let app = journey.flow_piped(&["shared-window", "tree", "31", "sub"], &[]);
        journey.until("the surface tree", |j| {
            j.app(app).log().contains("window ready")
        });
        let stop = journey.record_profile();
        let mut portal = Portal::open(journey);
        let source = portal.window(journey.window("tree").id);
        let stream = portal.start(journey, &source, (320, 240));
        composite(&portal.capture(journey, stream), false);
        assert!(journey.composed_on_gpu());
        journey.key("Super+2");
        journey.frames(2);
        assert!(journey.window("tree").rect.is_none());
        let callbacks = journey.app(app).log().matches("frame done").count();
        let commits = journey.app(app).log().matches("patch committed").count();
        journey.app(app).send("64 48 16 16 77");
        journey.until("the hidden commit", |j| {
            j.app(app).log().matches("patch committed").count() > commits
        });
        journey.frames(2);
        assert_eq!(
            journey.app(app).log().matches("frame done").count(),
            callbacks,
            "the hidden callback waits for an armed capture"
        );
        composite(&portal.capture(journey, stream), true);
        journey.until("the captured hidden frame callback", |j| {
            j.app(app).log().matches("frame done").count() > callbacks
        });
        journey.advance(Duration::from_nanos(1));
        no_scene_copy(&stop(), "hidden composite window");
    });
}
