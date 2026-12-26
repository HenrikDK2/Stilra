//! What is behind the lock screen: the desktop's current picture of each monitor, else what the
//! config names.
use std::{fs, path::Path};
use stilra_journey::{Desktop, Frame, Journey, Meta, Options, lockgreet};

const LOCK_BACKGROUND: Meta = Meta {
    name: "lock_background",
    risk: "The lock displays a disabled image in place of the requested solid background",
    doc: "docs/usage/session.md#session-lock",
    paths: &[
        "packages/stilra-lock/main/src/background.rs",
        "libs/facade/lock-screen/src/wallpaper/config.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

#[test]
fn lock_background() {
    let options = Options {
        outputs: 4,
        desktop: Desktop::Own(
            "the lock paints the case's own solid wallpaper config; a running wallpaper app would replace it",
        ),
        ..Options::default()
    };
    let width = options.size.0 as usize;
    stilra_journey::run(&LOCK_BACKGROUND, options, |journey| {
        let config = journey.root().join("config/stilra");
        fs::create_dir_all(&config).expect("config directory");
        fs::write(journey.home().join("red.ppm"), "P3 1 1 255 220 0 0").expect("red image");
        fs::write(
            config.join("config"),
            "wallpaper {\n path = ~/red.ppm\n mode = solid\n color = #0000dc\n}\n\
             wallpaper WM-2 {\n mode = @default\n}\n\
             wallpaper WM-3 {\n color = @default\n}\n\
             wallpaper WM-4 {\n color = #1e1e2e\n}\n",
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
        let frame = journey.until_frame("lock prompt and all backdrops", |frame| {
            frame.width == 4 * width && (0..4).all(|n| frame.rgb(n * width + 30, 30) != [0; 3])
        });
        let [red, green, blue] = frame.rgb(30, 30);
        assert!(
            blue > 100 && red < 8 && green < 8,
            "expected shaded blue, got {red},{green},{blue}"
        );
        assert_eq!(color(&frame, width + 30), 0, "fill reveals the red image");
        let reset = frame.rgb(2 * width + 30, 30);
        assert_eq!(
            reset,
            frame.rgb(3 * width + 30, 30),
            "explicit default color"
        );
        assert_ne!(reset, [red, green, blue], "the shared blue was reset");
    });
}
stilra_journey::catalog!(LOCK_BACKGROUND, LOCK_CURRENT_SLIDE, LOCK_WALLPAPERS);

const LOCK_CURRENT_SLIDE: Meta = Meta {
    name: "lock_current_slide",
    risk: "Lock chooses the first configured image or exposes a private window instead of the displayed slide",
    paths: &[
        "packages/stilra-lock/main",
        "packages/stilra-wallpaper/main",
        "libs/toolkit/image/wallpaper/src/wallpaper.rs",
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
        let _shown = Preview::prepare(journey.pid(), output, &image)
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

const LOCK_WALLPAPERS: Meta = Meta {
    name: "lock_wallpapers",
    risk: "a monitor shows another one's wallpaper behind the lock screen, a stretched copy, \
           the wallpaper from before a change, or none when it is plugged in while locked",
    doc: "docs/usage/monitors.md#primary-monitor",
    paths: &[
        "packages/stilra-lock/main",
        "packages/stilra-wallpaper/main",
        "libs/toolkit/image/wallpaper/src/wallpaper.rs",
        "libs/facade/lock-screen/src",
    ],
    ..LOCK_BACKGROUND
};

const RED: [u8; 3] = [230, 20, 20];
const GREEN: [u8; 3] = [20, 200, 20];
const BLUE: [u8; 3] = [20, 20, 230];

/// Twelve by six pixels: `edges` on the outer sixths, `middle` between them.
fn picture(path: &Path, edges: [u8; 3], middle: [u8; 3]) -> String {
    let row: Vec<_> = (0..12)
        .flat_map(|x| if (2..10).contains(&x) { middle } else { edges })
        .collect();
    let mut bytes = b"P6\n12 6\n255\n".to_vec();
    bytes.extend(row.repeat(6));
    fs::write(path, bytes).expect("write a picture");

    path.display().to_string()
}

/// The strongest channel at `x` in the middle row: which of the three colours is there.
fn color(frame: &Frame, x: usize) -> usize {
    let rgb = frame.rgb(x, 300);
    let strongest = (0..3).max_by_key(|&channel| rgb[channel]).expect("three");
    let others = (0..3).filter(|&channel| channel != strongest);
    let clear = others
        .map(|channel| rgb[channel])
        .all(|other| other + 25 < rgb[strongest]);
    assert!(clear, "a mix at {x}: {rgb:?}");

    strongest
}

fn lock(journey: &mut Journey) -> usize {
    let helper = lockgreet::lock_helper(&journey.home());
    let env = lockgreet::lock_env(&helper);
    let lock = lockgreet::launch(journey, env!("CARGO_BIN_EXE_stilra-lock"), &env);
    journey.until("the lock to draw", |journey| {
        lockgreet::printed(journey.app(lock), "drawn") > 0
    });
    lock
}

#[test]
fn lock_wallpapers() {
    let options = Options {
        size: (800, 600),
        outputs: 3,
        desktop: Desktop::Own(
            "the case gives each monitor its own picture and restarts the wallpaper app for it",
        ),
        ..Options::default()
    };
    let wallpaper = stilra_journey::wallpaper_app();
    stilra_journey::run(&LOCK_WALLPAPERS, options, |journey: &mut Journey| {
        let root = journey.root().to_owned();
        let shared = picture(&root.join("shared.ppm"), RED, BLUE);
        let green = picture(&root.join("green.ppm"), GREEN, GREEN);
        let start = |journey: &mut Journey, more: &str| {
            let config = root.join("wallpaper.conf");
            let text = format!("wallpaper {{\n path = {shared}\n}}\n{more}");
            fs::write(&config, text).expect("write the wallpaper config");
            let config = config.to_str().expect("utf-8 path");
            let exe = wallpaper.to_str().expect("utf-8 path");
            journey.launch(exe, &["--config", config])
        };
        journey.ctl("output off WM-3").expect("unplugged");
        journey
            .ctl("output mode 1200x600 WM-2")
            .expect("a wide monitor");
        let shown = start(journey, "");
        // The picture is twice as wide as high: only the wide monitor shows its edges.
        let edges = |frame: &Frame| [10, 400, 810, 1400].map(|x| color(frame, x));
        journey.until_frame("the shared picture on both", |frame| {
            frame.width == 2000 && frame.rgb(400, 300) == BLUE && frame.rgb(810, 300) == RED
        });

        journey.step("each monitor's own crop");
        let first = lock(journey);
        let frame = journey.frame();
        journey.shot_frame("crops", &frame);
        assert_eq!(edges(&frame), [2, 2, 0, 2]);
        journey.text("journey");
        journey.key("Return");
        assert!(journey.until_exit(first));

        journey.step("a picture of its own");
        journey.app(shown).kill();
        let blocks = format!(
            "wallpaper \"Stilra Virtual WM-2\" {{\n path = {green}\n}}\n\
             wallpaper WM-3 {{\n path = {green}\n}}\n"
        );
        start(journey, &blocks);
        journey.until_frame("the green one on WM-2 only", |frame| {
            frame.rgb(400, 300) == BLUE && frame.rgb(1400, 300) == GREEN
        });
        lock(journey);
        let frame = journey.frame();
        journey.shot_frame("own", &frame);
        assert_eq!(edges(&frame), [2, 2, 1, 1]);

        journey.step("plugged in while locked");
        journey.ctl("output on WM-3").expect("plugged in");
        let frame = journey.until_frame("the third monitor's own picture", |frame| {
            frame.width == 2800 && frame.rgb(2400, 300)[1] > 60
        });
        assert_eq!(edges(&frame), [2, 2, 1, 1]);
        assert_eq!([2010, 2400, 2790].map(|x| color(&frame, x)), [1; 3]);
    });
}
