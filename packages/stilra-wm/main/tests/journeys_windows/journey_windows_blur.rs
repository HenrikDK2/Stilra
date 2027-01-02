//! A blurred window keeps its blur while it moves.

use stilra_journey::{Control, Frame, Journey, Meta, Options, frame};
use wm_core::layout::Rect;

const WINDOWS_BLUR_MOVING: Meta = Meta {
    name: "windows_blur_moving",
    risk: "a translucent window that slides to a new place shows the sharp scene behind the \
           part of it that lies outside that place, and its blur only returns on arrival",
    doc: "docs/usage/display.md#appearance",
    paths: &[
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/main/src/render/effects",
        "packages/stilra-wm/main/src/render/animation",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/window-ops/src",
    ],
    ..Meta::DEFAULT
};

/// How far the 28 px blur mixes in what lies beside a place, such as the next window.
const REACH: i32 = 96;

/// Where the frame shows glass that the window beside it does not color.
fn glass(journey: &Journey) -> Vec<Rect> {
    journey
        .windows()
        .iter()
        .filter_map(|window| window.drawn)
        .map(|[x, y, w, h]| Rect::new(x + REACH, y + 4, w - 2 * REACH, h - 8))
        .collect()
}

/// Pixels that showed glass in `still` and do now, and how many of them changed.
fn changed(journey: &mut Journey, still: &Frame, before: &[Rect]) -> (usize, usize) {
    let moving = journey.frame();
    let (mut changed, mut compared) = (0, 0);

    for now in glass(journey) {
        for before in before {
            let both = now.clip(*before);
            for y in (both.y..both.y + both.h).step_by(3) {
                for x in (both.x..both.x + both.w).step_by(3) {
                    let at = (x as usize, y as usize);
                    let near = frame::distance(still.rgb(at.0, at.1), moving.rgb(at.0, at.1)) <= 3;
                    changed += usize::from(!near);
                    compared += 1;
                }
            }
        }
    }

    (changed, compared)
}

#[test]
fn windows_blur_moving() {
    // Two equal windows of one color: a place shows the same glass whichever is over it.
    let options = Options {
        config: "app journey-glass {\n opacity = 40%\n blur = 28\n}\n\
                 animations {\n enabled = yes\n open = off\n retile = linear 480ms\n \
                 workspace = off\n focus = off\n close = off\n}\n\
                 focus-indicator = off\nlayout uneven {\n columns = 1 3\n}\n\
                 layout equal {\n columns = 1 1\n}\n"
            .into(),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_BLUR_MOVING, options, |journey: &mut Journey| {
        let client = journey.add_client();

        for _ in 0..2 {
            journey
                .client(client)
                .create_window("journey-glass", 0x20_60_c0);
        }

        journey.until("both windows to tile", |journey| {
            journey.windows().len() == 2 && journey.animation().settled
        });

        for step in ["to equal columns", "to uneven columns"] {
            journey.frames(2);
            let (still, before) = (journey.frame(), glass(journey));
            journey.key("Super+Tab");
            let mut frames = 0;

            loop {
                journey.frames(1);

                if journey.animation().settled {
                    break;
                }

                let (changed, compared) = changed(journey, &still, &before);
                assert!(compared > 30_000, "{step}: only {compared} pixels of glass");
                assert_eq!(
                    changed, 0,
                    "{step}, frame {frames}: of {compared} pixels of glass"
                );
                frames += 1;
            }

            // 480 ms at the 120 Hz fixture refresh is ~57 frames.
            assert!(frames >= 40, "{step}: {frames} frames of the animation");
        }
    });
}

stilra_journey::catalog!(WINDOWS_BLUR_MOVING);
