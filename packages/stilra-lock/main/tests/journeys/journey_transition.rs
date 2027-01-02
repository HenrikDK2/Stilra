//! Exercise both sides of the lock with private content under the prompt.
use stilra_journey::{Control, Desktop, Meta, Options, frame, lockgreet};

const LOCK_TRANSITION: Meta = Meta {
    name: "lock_transition",
    risk: "Lock and unlock jump to their final frames, reveal a private window during entry, or leave animation running at rest",
    doc: "docs/usage/session.md#session-lock",
    paths: &[
        "packages/stilra-lock/main",
        "packages/stilra-wm/lifecycle/src/session_lock.rs",
        "packages/stilra-wm/main/src/render/animation",
        "packages/stilra-wm/gpu-scene/src/scene.rs",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window-ops/src",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

#[test]
fn lock_transition() {
    let options = Options {
        size: (640, 552),
        config: "output {\n scale = 1.15\n}\n".into(),
        desktop: Desktop::Own("measures the fade over the case's own solid blue wallpaper"),
        animations: true,
        outputs: 2,
        ..Options::default()
    };
    stilra_journey::run(&LOCK_TRANSITION, options, |journey| {
        let config = journey.root().join("config/stilra");
        std::fs::create_dir_all(&config).expect("config directory");
        std::fs::write(
            config.join("config"),
            "wallpaper {\n mode = solid\n color = #346fcb\n}\n",
        )
        .expect("blue wallpaper");
        let client = journey.add_client();
        journey.client(client).create_window("secret", 0x00ff00);
        journey.until_frame("private green window", |frame| {
            frame.rgb(120, 120) == [0, 255, 0]
        });
        journey.until("desktop settled", |j| j.animation().settled);
        journey.shot("desktop");

        let helper = lockgreet::lock_helper(&journey.home());
        let lock = lockgreet::launch(
            journey,
            env!("CARGO_BIN_EXE_stilra-lock"),
            &lockgreet::lock_env(&helper),
        );
        journey.until("lock drawn", |j| {
            lockgreet::printed(j.app(lock), "drawn") > 0
        });
        journey.frames(1);
        journey.shot("entry-start");
        let start = journey.frame();
        journey.frames(6);
        journey.shot("entry-middle");
        let middle = journey.frame();
        journey.until("lock settled", |j| j.animation().settled);
        journey.shot("locked");
        let locked = journey.frame();

        for x in [120, 760] {
            let blue = |image: &stilra_journey::Frame| {
                let [_, green, blue] = image.rgb(x, 120);
                assert!(green < blue, "only the blue lock over the blank output");
                blue
            };
            assert!(
                blue(&start) + 4 < blue(&middle) && blue(&middle) + 4 < blue(&locked),
                "lock eases in on both outputs"
            );
        }

        journey.text("journey");
        journey.key("Return");
        assert!(journey.until_exit(lock));
        journey.frames(1);
        journey.shot("return-start");
        let first = journey.frame().rgb(120, 120);
        journey.frames(6);
        journey.shot("return-middle");
        let next = journey.frame().rgb(120, 120);
        journey.until("desktop settled again", |j| j.animation().settled);
        journey.shot("restored");
        let last = journey.frame().rgb(120, 120);
        assert!(
            first[1] + 4 < next[1] && next[1] + 4 < last[1],
            "the desktop eases back in"
        );
        assert_eq!(frame::distance(last, [0, 255, 0]), 0);
    });
}

const LOCK_INTERRUPTION: Meta = Meta {
    name: "lock_interruption",
    risk: "An interrupted lock reveals a fullscreen window, ignores input or keeps a stale scrim through a reduced-motion relock",
    ..LOCK_TRANSITION
};

#[test]
fn lock_interruption() {
    let options = Options {
        size: (640, 552),
        config: "animations {\n enabled = yes\n open = linear 1s\n close = linear 1s\n}\n".into(),
        desktop: Desktop::Own("measures the fade over the case's own solid blue wallpaper"),
        ..Options::default()
    };
    stilra_journey::run(&LOCK_INTERRUPTION, options, |journey| {
        let config = journey.root().join("config/stilra");
        std::fs::create_dir_all(&config).expect("config directory");
        let file = config.join("config");
        let wallpaper = "wallpaper {\n mode = solid\n color = #346fcb\n}\n";
        std::fs::write(&file, wallpaper).expect("blue wallpaper");
        let helper = lockgreet::lock_helper(&journey.home());
        let start = |journey: &mut stilra_journey::Journey| {
            let client = lockgreet::launch(
                journey,
                env!("CARGO_BIN_EXE_stilra-lock"),
                &lockgreet::lock_env(&helper),
            );
            journey.until("lock drawn", |j| {
                lockgreet::printed(j.app(client), "drawn") > 0
            });
            journey.frames(1);
            client
        };
        let client = journey.add_client();
        journey.client(client).create_window("secret", 0x00ff00);
        journey.until("desktop", |j| !j.windows().is_empty());
        journey.key("Super+f");
        journey.advance(std::time::Duration::from_secs(2));
        assert_eq!(journey.frame().rgb(120, 120), [0, 255, 0]);

        let first = start(journey);
        journey.advance(std::time::Duration::from_millis(400));
        assert!(journey.composed_on_gpu(), "do not bypass the fade");
        let entering = journey.frame().rgb(120, 120);
        assert!(entering[1] < entering[2]);
        journey.shot("entry-interrupted");
        // Only the compositor's supervised child may replace a dead owner; a
        // second public lock client is refused while the session stays locked.
        let printed = lockgreet::prepare_recovery(journey, env!("CARGO_BIN_EXE_stilra-lock"));
        journey.app(first).kill();
        // Before the supervised replacement connects and starts its own fade.
        let early = "checks the dead owner's fade before its replacement connects";
        journey.frames_unsettled(early, 2);
        let blank = journey.frame_unsettled(early).rgb(120, 120);
        assert!(blank[1] < blank[2] && blank[2] < entering[2]);
        assert!(!journey.animation().running, "cancel a dead owner's fade");

        journey.until("the supervised replacement to draw", |_| printed("drawn"));
        journey.text("journey");
        journey.key("Return");
        let returning = journey
            .until_frame("the replacement to unlock", |frame| {
                let [_, green, blue] = frame.rgb(120, 120);
                green > blue
            })
            .rgb(120, 120);
        assert!(returning[1] > returning[2] && returning[1] < 255);

        std::fs::write(&file, format!("{wallpaper}animations = off\n")).expect("reduced motion");
        assert!(journey.reload_config().is_empty());
        let reduced = start(journey);
        assert!(!journey.animation().running, "cancel the previous return");
        assert!(journey.frame().rgb(120, 120)[2] > entering[2]);
        journey.shot("relocked");
        journey.text("journey");
        journey.key("Return");
        assert!(journey.until_exit(reduced));
        journey.frames(1);
        assert_eq!(journey.frame().rgb(120, 120), [0, 255, 0]);
        assert!(!journey.animation().running, "no reduced-motion ticks");
    });
}

const LOCK_OUTPUT_CHANGE: Meta = Meta {
    name: "lock_output_change",
    risk: "Replacing an output mid-fade leaves a stale shade on the remaining prompt or reveals a desktop on a new monitor",
    ..LOCK_TRANSITION
};

#[test]
fn lock_output_change() {
    let options = Options {
        size: (800, 800),
        outputs: 2,
        ..Options::default()
    };
    stilra_journey::run(&LOCK_OUTPUT_CHANGE, options, |journey| {
        let config = "output {\n scale = 2\n}\nanimations {\n open = linear 1s\n}\nwallpaper {\n mode = solid\n color = #346fcb\n}\n";
        assert!(journey.configure(config).is_empty());
        let helper = lockgreet::lock_helper(&journey.home());
        // The running wallpaper app does not follow the case's config.
        let picture = journey.root().join("blue.ppm");
        std::fs::write(&picture, "P3 1 1 255 52 111 203").expect("blue picture");
        let mut env = lockgreet::lock_env(&helper);
        env.push(("LOCK_WALLPAPER", picture.display().to_string()));
        let lock = lockgreet::launch(journey, env!("CARGO_BIN_EXE_stilra-lock"), &env);
        journey.until("lock drawn", |j| {
            lockgreet::printed(j.app(lock), "drawn") > 0
        });
        journey.advance(std::time::Duration::from_millis(300));
        let middle = journey.frame().rgb(120, 120);
        let one = format!("{config}output WM-2 {{\n enabled = no\n}}\n");
        assert!(journey.configure(&one).is_empty());
        journey.advance(std::time::Duration::from_secs(2));
        let remaining = journey.frame();
        assert_eq!(remaining.width, 800);
        assert!(remaining.rgb(120, 120)[2] > middle[2]);
        journey.shot("remaining-2x");

        assert!(journey.configure(config).is_empty());
        let new_output = journey.until_frame("a second lock surface", |frame| {
            frame.width == 1600 && frame.rgb(920, 120)[2] > 45
        });
        assert_eq!(new_output.rgb(120, 120), remaining.rgb(120, 120));
        assert!(new_output.rgb(920, 120)[2] < remaining.rgb(120, 120)[2]);
        journey.advance(std::time::Duration::from_secs(2));
        let both = journey.frame();
        assert_eq!(both.rgb(920, 120), remaining.rgb(120, 120));
        assert!(!journey.animation().running);
    });
}

stilra_journey::catalog!(LOCK_TRANSITION, LOCK_INTERRUPTION, LOCK_OUTPUT_CHANGE);
