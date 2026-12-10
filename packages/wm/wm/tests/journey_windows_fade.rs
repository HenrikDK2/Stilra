//! Translucent and fading windows blend with what is behind them, frame by frame.
//!
//! On the frozen clock every animation frame is stepped and sampled exactly, so the
//! intermediate frames Python's `windows` case raced to catch are always observed.

use stilra_journey::{Clock, Control, Journey, Meta, Options, frame};

const WINDOWS_OPACITY: Meta = Meta {
    name: "windows_opacity",
    risk: "a window configured to 50% opacity draws opaque or invisible instead of an even \
           blend with the wallpaper behind it",
    doc: "docs/behavior/behavior-rendering.md#translucency-blur-frost",
    paths: &[
        "packages/wm/wm/src/render",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey windows.py step 'change foot opacity and check the wallpaper \
               behind it' (case windows; the live config edit is replaced by the config at \
               start, config reload is the config cases' concern)",
};

const WINDOWS_CLOSE_FADE: Meta = Meta {
    name: "windows_close_fade",
    risk: "a closing window vanishes in one frame instead of fading out over the configured \
           close animation, or its ghost stays behind",
    doc: "docs/behavior/behavior-rendering.md#animations",
    paths: &[
        "packages/wm/wm/src/render/animation",
        "packages/wm/wm/src/state",
        "packages/wm/wm-gpu/src",
        "packages/wm/wm-effects/src",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey windows.py step 'watch foot fade out with the configured close \
               animation' (case windows; foot replaced by an in-process test client)",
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

    journey.window("journey-a").content.expect("laid out")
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

stilra_journey::catalog!(WINDOWS_OPACITY, WINDOWS_CLOSE_FADE);
