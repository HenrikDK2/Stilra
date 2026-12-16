//! Without a wallpaper companion, explicit solid mode still overrides the image.
use std::fs;
use stilra_journey::{Desktop, Meta, Options, lockgreet};

const LOCK_BACKGROUND: Meta = Meta {
    name: "lock_background",
    risk: "The lock displays a disabled image in place of the requested solid background",
    doc: "docs/usage/session.md#session-lock",
    paths: &["packages/stilra-lock/main/src/background.rs"],
    replaces: "",
    ..Meta::DEFAULT
};

#[test]
fn lock_background() {
    let options = Options {
        desktop: Desktop::Own(
            "the lock paints the case's own solid wallpaper config; a running wallpaper app would replace it",
        ),
        ..Options::default()
    };
    stilra_journey::run(&LOCK_BACKGROUND, options, |journey| {
        let config = journey.root().join("config/stilra");
        fs::create_dir_all(&config).expect("config directory");
        fs::write(journey.home().join("red.ppm"), "P3 1 1 255 220 0 0").expect("red image");
        fs::write(
            config.join("config"),
            "wallpaper {\n path = ~/red.ppm\n mode = solid\n color = #0000dc\n}\n",
        )
        .expect("solid blue wallpaper");
        let helper = lockgreet::lock_helper(&journey.home());
        let lock = lockgreet::launch(
            journey,
            env!("CARGO_BIN_EXE_stilra-lock"),
            &lockgreet::lock_env(&helper),
        );
        journey.until("lock drawn", |j| {
            lockgreet::printed(j.app(lock), "drawn") > 0
        });
        let frame = journey.until_frame("lock prompt", |frame| frame.rgb(30, 30) != [0; 3]);
        let [red, green, blue] = frame.rgb(30, 30);
        assert!(
            blue > 100 && red < 8 && green < 8,
            "expected shaded blue, got {red},{green},{blue}"
        );
    });
}
stilra_journey::catalog!(LOCK_BACKGROUND, LOCK_CURRENT_SLIDE);

const LOCK_CURRENT_SLIDE: Meta = Meta {
    name: "lock_current_slide",
    risk: "Lock chooses the first configured image or exposes a private window instead of the displayed slide",
    paths: &[
        "packages/stilra-lock/main",
        "packages/stilra-wallpaper/main",
        "libs/toolkit/image/src/wallpaper.rs",
    ],
    ..LOCK_BACKGROUND
};

#[test]
fn lock_current_slide() {
    use stilra_image::{Image, wallpaper::Preview};

    let options = Options {
        size: (800, 600),
        desktop: Desktop::Own(
            "the lock shows a wallpaper image the case hands it, which a running wallpaper app would replace",
        ),
        config: "output {\n scale = 1.2\n}\n".into(),
        ..Options::default()
    };
    stilra_journey::run(&LOCK_CURRENT_SLIDE, options, |journey| {
        let helper = lockgreet::lock_helper(&journey.home());
        let env = lockgreet::lock_env(&helper);
        let lock = env!("CARGO_BIN_EXE_stilra-lock");
        let client = journey.add_client();
        journey.client(client).create_window("secret", 0x00ff00);
        journey.until_frame("private green window", |frame| {
            frame.rgb(120, 120) == [0, 255, 0]
        });

        // Read the actual registry name from the first lock's Wayland log.
        let first = lockgreet::launch(journey, lock, &env);
        journey.until("first lock drawn", |j| {
            lockgreet::printed(j.app(first), "drawn") > 0
        });
        let output = journey
            .app(first)
            .log()
            .lines()
            .find_map(|line| {
                let args = line.split_once(".bind(")?.1;
                let (id, interface) = args.split_once(',')?;
                interface
                    .contains("\"wl_output\"")
                    .then(|| id.parse().ok())
                    .flatten()
            })
            .expect("advertised output");
        journey.text("journey");
        journey.key("Return");
        assert!(journey.until_exit(first));
        journey.until_frame("green window after unlock", |frame| {
            frame.rgb(120, 120) == [0, 255, 0]
        });

        let config = journey.root().join("config/stilra");
        fs::create_dir_all(&config).expect("config directory");
        fs::write(journey.home().join("red.ppm"), "P3 1 1 255 220 0 0").expect("red image");
        fs::write(config.join("config"), "wallpaper {\n path = ~/red.ppm\n}\n")
            .expect("red configuration");
        let image = Image {
            width: 1,
            height: 1,
            pixels: vec![0xff0000dc],
        };
        let _shown = Preview::prepare(std::process::id(), output, &image)
            .and_then(Preview::present)
            .expect("publish blue wallpaper");
        let second = lockgreet::launch(journey, lock, &env);
        journey.until("second lock drawn", |j| {
            lockgreet::printed(j.app(second), "drawn") > 0
        });
        let frame = journey.until_frame("lock covers private window", |frame| {
            frame.rgb(120, 120) != [0, 255, 0]
        });
        let [red, green, blue] = frame.rgb(120, 120);
        assert!(
            blue > 100 && red < 8 && green < 8,
            "expected shaded blue, got {red},{green},{blue}"
        );
    });
}
