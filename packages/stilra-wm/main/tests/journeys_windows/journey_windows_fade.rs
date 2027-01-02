//! Translucent and fading windows blend with what is behind them, frame by frame.
//!
//! On the frozen clock every animation frame is stepped and sampled exactly, so the
//! intermediate frames Python's `windows` case raced to catch are always observed.

use stilra_journey::{Control, Journey, Meta, Options, frame};

const WINDOWS_OPACITY: Meta = Meta {
    name: "windows_opacity",
    risk: "a window configured to 50% opacity draws opaque or invisible instead of an even \
           blend with the wallpaper behind it",
    doc: "docs/usage/display.md#appearance",
    paths: &[
        "packages/stilra-wm/main/src/render",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/hdr/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/window-ops/src/overview.rs",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/main/tests/unit/render",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "python journey windows.py step 'change foot opacity and check the wallpaper \
               behind it' (case windows; the live config edit is replaced by the config at \
               start, config reload is the config cases' concern)",
    ..Meta::DEFAULT
};

const WINDOWS_CLOSE_FADE: Meta = Meta {
    name: "windows_close_fade",
    risk: "a closing window vanishes in one frame instead of fading out over the configured \
           close animation, or its ghost stays behind",
    doc: "docs/usage/display.md#animations",
    paths: &[
        "packages/stilra-wm/main/src/render/animation",
        "packages/stilra-wm/main/src/state",
        "packages/stilra-wm/gpu/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/effects/src",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "python journey windows.py step 'watch foot fade out with the configured close \
               animation' (case windows; foot replaced by an in-process test client)",
    ..Meta::DEFAULT
};

const WINDOWS_CLOSE_FADE_LOSS: Meta = Meta {
    name: "windows_close_fade_loss",
    risk: "a GPU lost while a window fades out ends the session, because its closing \
           snapshot was a texture of the lost device",
    doc: "docs/usage/display.md#renderer-selection-and-recovery",
    paths: &[
        "packages/stilra-wm/main/src/render/animation",
        "packages/stilra-wm/main/src/render/gpu",
        "packages/stilra-wm/gpu-frame/src",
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
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/main/tests/unit/render/gpu",
        "packages/stilra-wm/window-ops/src",
    ],
    ..Meta::DEFAULT
};

const FRONT: u32 = 0xe0_30_20;

fn open(journey: &mut Journey, color: u32) -> [i32; 4] {
    let client = journey.add_client();
    journey.client(client).create_window("journey-a", color);
    journey.until("journey-a to settle", |journey| {
        journey
            .windows()
            .first()
            .is_some_and(|window| window.rect.is_some())
            && journey.animation().settled
    });
    journey.frames(1);

    journey.content("journey-a")
}

fn middle([x, y, w, h]: [i32; 4]) -> (usize, usize) {
    ((x + w / 2) as usize, (y + h / 2) as usize)
}

#[test]
fn windows_opacity() {
    let options = Options {
        config: "window {\n opacity = 50%\n}\n".into(),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_OPACITY, options, |journey: &mut Journey| {
        journey.frames(1);
        let empty = journey.frame();
        let content = open(journey, FRONT);
        let (x, y) = middle(content);
        let back = empty.rgb(x, y);
        let seen = journey.frame().rgb(x, y);
        let blend = |front: u8, back: u8| (u16::from(front) + u16::from(back)) / 2;
        let expected: Vec<u16> = frame::rgb(FRONT)
            .into_iter()
            .zip(back)
            .map(|(front, back)| blend(front, back))
            .collect();

        assert!(
            seen.iter()
                .zip(&expected)
                .all(|(&value, &want)| u16::from(value).abs_diff(want) <= 3),
            "50% opacity: {seen:?} over wallpaper {back:?}, expected about {expected:?}"
        );
    });
}

/// Whether `value` lies strictly between `first` and `second` with `margin` on both sides.
fn between(value: u8, first: u8, second: u8, margin: u8) -> bool {
    first.min(second).saturating_add(margin) < value
        && value < first.max(second).saturating_sub(margin)
}

#[test]
fn windows_close_fade() {
    let options = Options {
        config: "animations {\n enabled = yes\n open = off\n retile = off\n \
                 workspace = off\n focus = off\n close = linear 480ms\n}\n"
            .into(),
        ..Options::default()
    };

    stilra_journey::run(&WINDOWS_CLOSE_FADE, options, |journey: &mut Journey| {
        journey.frames(1);
        let empty = journey.frame();
        let content = open(journey, FRONT);
        let (x, y) = middle(content);
        let (back, front) = (empty.rgb(x, y), journey.frame().rgb(x, y));
        journey.key("Super+d");
        let mut seen = Vec::new();

        while seen.len() < 120 {
            journey.frames(1);
            seen.push(journey.frame().rgb(x, y));

            if journey.windows().is_empty() && journey.animation().settled {
                break;
            }
        }

        assert!(journey.windows().is_empty(), "Super+d closed the window");
        let faded = seen
            .iter()
            .filter(|pixel| between(pixel[0], front[0], back[0], 3))
            .count();
        // 480 ms at the 120 Hz fixture refresh is ~57 frames; most must be in between.
        assert!(
            faded >= 20,
            "close fade: {faded} intermediate frames between {front:?} and {back:?}: {seen:?}"
        );
        assert_eq!(
            journey.frame().rgb(x, y),
            back,
            "the closed window left nothing behind"
        );
    });
}

#[test]
fn windows_close_fade_loss() {
    let options = Options {
        config: "animations {\n enabled = yes\n open = off\n retile = off\n \
                 workspace = off\n focus = off\n close = linear 480ms\n}\n"
            .into(),
        ..Options::default()
    };

    stilra_journey::run(
        &WINDOWS_CLOSE_FADE_LOSS,
        options,
        |journey: &mut Journey| {
            journey.frames(1);
            let empty = journey.frame();
            let (x, y) = middle(open(journey, FRONT));
            let (back, front) = (empty.rgb(x, y), journey.frame().rgb(x, y));
            journey.key("Super+d");
            journey.frames(10);
            let fading = journey.frame().rgb(x, y);
            assert!(
                between(fading[0], front[0], back[0], 3),
                "the window fades before the loss: {fading:?}"
            );

            journey.lose_device_on_next_submit();
            journey.frames(3);
            assert!(!journey.device_loss_pending(), "the device loss struck");
            assert!(journey.gpu_fallback(), "the renderer was rebuilt");
            // The rebuilt renderer draws the wallpaper again some frames later.
            journey.until("the wallpaper without the snapshot", |journey| {
                journey.frame().rgb(x, y) == back && journey.animation().settled
            });
        },
    );
}

stilra_journey::catalog!(WINDOWS_OPACITY, WINDOWS_CLOSE_FADE, WINDOWS_CLOSE_FADE_LOSS);
