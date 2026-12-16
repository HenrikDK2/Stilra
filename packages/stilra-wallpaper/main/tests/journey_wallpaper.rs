//! The wallpaper companion: slideshow slide and cut, the owner default block, the
//! background surviving workspace switches, and the frame handed to the login screen.

use std::{fs, path::Path, time::Duration};
use stilra_image::published;
use stilra_journey::{Control, Frame, Journey, Meta, Options, frame};

const WALLPAPER_SLIDESHOW: Meta = Meta {
    name: "wallpaper_slideshow",
    risk: "a slideshow image is not centre-cropped by fill, the slide starts from a re-read file \
           instead of the shown image, the next image never arrives, or a zero-duration \
           transition shows a blend instead of a cut",
    doc: "docs/usage/display.md#appearance",
    paths: &["packages/stilra-wallpaper/main", "libs/toolkit/image"],
    replaces: "python journey visuals.py wallpaper (case wallpaper, slideshow slide and cut \
               steps; the mixed-scale second output stays tier 2)",
    ..Meta::DEFAULT
};

const WALLPAPER_CUT: Meta = Meta {
    name: "wallpaper_cut",
    ..WALLPAPER_SLIDESHOW
};

const WEBP_FOLDER: Meta = Meta {
    name: "wallpaper_webp_folder",
    risk: "A wallpaper folder containing only WebP photos shows the fallback color",
    replaces: "",
    ..WALLPAPER_SLIDESHOW
};

const WALLPAPER_DEFAULT: Meta = Meta {
    name: "wallpaper_default",
    risk: "the owner wallpaper block (path = @default, solid #1e1e2e) does not paint behind \
           windows, or the background vanishes on an empty workspace or after switching back",
    doc: "docs/usage/display.md#appearance",
    paths: &[
        "packages/stilra-wallpaper/main",
        "packages/stilra-wm/main/src",
    ],
    replaces: "python journey wallpaper_default.py (case wallpaper-default; the HDR step stays \
               tier 2)",
    ..Meta::DEFAULT
};

const WALLPAPER_HANDOFF: Meta = Meta {
    name: "wallpaper_handoff",
    risk: "the login screen shows another picture than the desktop's first frame: the frame \
           is not published, differs from the screen, or the next session starts elsewhere",
    doc: "docs/usage/greeter.md#wallpaper",
    paths: &[
        "packages/stilra-wallpaper/main",
        "libs/toolkit/image/src/published.rs",
        "libs/toolkit/image/src/shown.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const BLUE: [u8; 3] = [0x1e, 0x1e, 0x2e];
const RED: [u8; 3] = [0xbe, 0x30, 0x24];
/// A 60 px outer gap leaves the wallpaper visible around the tiled window.
const GAPS: &str = "gaps {\n outer = 60\n}\n";
const INTERVAL_MS: u64 = 700;

fn ppm(path: &Path, width: usize, height: usize, colors: &[[u8; 3]]) {
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();

    for color in colors {
        bytes.extend(color);
    }

    fs::write(path, bytes).expect("write the image");
}

/// Three probe points in the 60 px outer gap, where the tiled window leaves the wallpaper bare
/// (the Python `desktop_color` probes under a terminal that is not tiled there).
fn desktop_is(frame: &Frame, color: [u8; 3]) -> bool {
    let (width, height) = (frame.width, frame.height);

    [(20, 20), (width - 20, 20), (width - 20, height - 20)]
        .into_iter()
        .all(|(x, y)| frame.rgb(x, y) == color)
}

/// A folder of two 1x4 images and a config with the wallpaper block; returns its path.
fn slideshow(journey: &Journey, duration: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let folder = journey.home().join("slides");
    fs::create_dir_all(&folder).expect("create the folder");
    ppm(&folder.join("01.ppm"), 1, 4, &[BLUE, RED, RED, BLUE]);
    ppm(&folder.join("02.ppm"), 1, 4, &[RED, BLUE, BLUE, RED]);
    let config = journey.root().join("wallpaper.conf");
    fs::write(
        &config,
        format!(
            "wallpaper {{\npath = {}\nmode = fill\ninterval = {INTERVAL_MS}ms\n\
             order = sorted\ntransition = slide\nduration = {duration}\n}}\n",
            folder.display()
        ),
    )
    .expect("write the config");

    (folder, config)
}

/// A tiled client window: it makes the compositor present its first frame.
fn window(journey: &mut Journey) {
    let client = journey.add_client();
    journey.client(client).create_window("terminal", 0x30_40_50);
    journey.until("the window to map", |j| j.windows().len() == 1);
}

fn launch(journey: &mut Journey, config: &Path) -> usize {
    let config = config.to_str().expect("utf-8 path");

    journey.launch(
        env!("CARGO_BIN_EXE_stilra-wallpaper"),
        &["--config", config],
    )
}

#[test]
fn wallpaper_slideshow() {
    stilra_journey::run(
        &WALLPAPER_SLIDESHOW,
        Options {
            config: GAPS.into(),
            ..Options::default()
        },
        |journey: &mut Journey| {
            let (folder, config) = slideshow(journey, "300ms");
            launch(journey, &config);
            journey.until("the wallpaper layer", |j| {
                j.layer("wallpaper")
                    .is_some_and(|layer| layer.rect.is_some())
            });
            window(journey);
            journey.until_frame("fill to centre-crop the first image to red", |frame| {
                desktop_is(frame, RED)
            });

            // The slide starts from the image on screen, not from the rewritten file.
            ppm(&folder.join("01.ppm"), 1, 1, &[[0, 255, 0]]);
            journey.advance(Duration::from_millis(INTERVAL_MS));
            journey.until_frame("the slide to show red beside blue", |frame| {
                let middle = frame.height / 2;
                frame.rgb(20, middle) == RED && frame.rgb(frame.width - 20, middle) == BLUE
            });
            journey.until_frame("the next image", |frame| desktop_is(frame, BLUE));
        },
    );
}

#[test]
fn wallpaper_cut() {
    stilra_journey::run(
        &WALLPAPER_CUT,
        Options {
            config: GAPS.into(),
            ..Options::default()
        },
        |journey: &mut Journey| {
            let (_, config) = slideshow(journey, "0ms");
            launch(journey, &config);
            journey.until("the wallpaper layer", |j| {
                j.layer("wallpaper")
                    .is_some_and(|layer| layer.rect.is_some())
            });
            window(journey);
            journey.until_frame("the first image", |frame| desktop_is(frame, RED));
            journey.advance(Duration::from_millis(INTERVAL_MS));

            // A cut never shows a blend: every frame is wholly red or wholly blue.
            let mut seen_blue = false;

            for _ in 0..40 {
                journey.frames(1);
                let frame = journey.frame();
                let (red, blue) = (desktop_is(&frame, RED), desktop_is(&frame, BLUE));
                assert!(red || blue, "a frame mixed the two images");
                seen_blue |= blue;
            }

            assert!(seen_blue, "the wallpaper cut to the next image");
            let _ = frame::changed;
        },
    );
}

#[test]
fn wallpaper_default() {
    stilra_journey::run(
        &WALLPAPER_DEFAULT,
        Options {
            config: GAPS.into(),
            ..Options::default()
        },
        |journey: &mut Journey| {
            let config = journey.root().join("wallpaper.conf");
            fs::write(
                &config,
                "wallpaper {\npath = @default\nmode = fill\ncolor = #1e1e2e\ninterval = @default\n\
                 order = random\ntransition = fade\nduration = 600ms\n}\n",
            )
            .expect("write the config");
            launch(journey, &config);
            journey.until("the wallpaper layer", |j| {
                j.layer("wallpaper")
                    .is_some_and(|layer| layer.rect.is_some())
            });
            window(journey);
            let around = |frame: &Frame| {
                // Outside the tile: the wallpaper shows in the gaps and corners.
                frame.rgb(10, 10) == BLUE && frame.rgb(frame.width - 10, frame.height - 10) == BLUE
            };

            journey.until_frame("the owner wallpaper to paint", |frame| around(frame));

            journey.key("Super+2");
            journey.until_frame("the wallpaper on an empty workspace", |frame| {
                desktop_is(frame, BLUE)
            });
            journey.key("Super+1");
            journey.until_frame("the wallpaper after switching back", |frame| around(frame));
        },
    );
}

#[test]
fn wallpaper_webp_folder() {
    stilra_journey::run(&WEBP_FOLDER, Options::default(), |journey: &mut Journey| {
        let slides = journey.home().join("slides");
        let nested = slides.join("photos");
        fs::create_dir_all(&nested).unwrap();
        fs::write(
            nested.join("green.WeBp"),
            include_bytes!("../../../../libs/toolkit/image/tests/images/webp-green.webp"),
        )
        .unwrap();
        let config = journey.root().join("wallpaper.conf");
        fs::write(
            &config,
            format!(
                "wallpaper {{\npath = {}\nmode = tile\ncolor = #123456\n}}\n",
                slides.display()
            ),
        )
        .unwrap();

        launch(journey, &config);
        let green = [0, 255, 0];
        let frame = journey.until_frame("the wallpaper to appear", |frame| {
            desktop_is(frame, green) || desktop_is(frame, [0x12, 0x34, 0x56])
        });
        journey.shot("webp-folder");
        assert!(desktop_is(&frame, green), "the folder scan skipped WebP");
    });
}

/// Plays the login screen's backdrop service: stores what the next publish sends.
fn backdrop_service(socket: &Path, store: &Path) -> std::thread::JoinHandle<()> {
    let listener = std::os::unix::net::UnixListener::bind(socket).expect("bind the service");
    let store = store.to_owned();

    std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("the wallpaper publishes");
        published::receive(&stream, &store).expect("a valid frame");
    })
}

/// Whether the screen shows exactly `image`, pixel for pixel.
fn shows(frame: &Frame, image: &stilra_image::Image) -> bool {
    (frame.width, frame.height) == (image.width, image.height)
        && frame
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .zip(&image.pixels)
            .all(|(bgra, pixel)| bgra[..3] == pixel.to_le_bytes()[..3])
}

#[test]
fn wallpaper_handoff() {
    stilra_journey::run(
        &WALLPAPER_HANDOFF,
        Options::default(),
        |journey: &mut Journey| {
            // The standard desktop: built-in defaults plus the standard wallpaper.
            let config = journey.root().join("wallpaper.conf");
            let picture = journey.home().join("standard-wallpaper.png");
            fs::copy(
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../../tools/fixtures/wallpaper.png"
                ),
                &picture,
            )
            .expect("copy the standard wallpaper");
            fs::write(
                &config,
                format!("wallpaper {{\n path = {}\n}}\n", picture.display()),
            )
            .expect("write the config");
            let (socket, store) = (
                journey.root().join("backdrop"),
                journey.root().join("backdrops"),
            );
            let socket_env = socket.to_str().expect("utf-8 path").to_owned();
            let env = [("STILRA_BACKDROP_SOCKET", socket_env.as_str())];
            let bare = journey.frame();

            let service = backdrop_service(&socket, &store);
            let config_arg = config.to_str().expect("utf-8 path");
            let first = journey.launch_env(
                env!("CARGO_BIN_EXE_stilra-wallpaper"),
                &["--config", config_arg],
                &env,
            );
            journey.until_frame("the wallpaper", |frame| frame.bgra != bare.bgra);
            journey.until("the frame to reach the login screen", |_| {
                service.is_finished()
            });
            service.join().expect("the service stored the frame");
            let uid = stilra_sys::peercred::effective_uid();
            let frames = published::read_account(&store, uid);
            let [(output, greeter)] = frames.as_slice() else {
                panic!("one published output, got {}", frames.len());
            };
            assert_eq!(output, "WM-1");
            let login = Frame {
                width: greeter.width,
                height: greeter.height,
                bgra: greeter
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_le_bytes())
                    .collect(),
            };
            journey.shot_frame("greeter-source", &login);

            // The next session: its very first wallpaper frame is the login screen's picture.
            journey.app(first).kill();
            journey.until_frame("the wallpaper to go", |frame| frame.bgra == bare.bgra);
            journey.launch_env(
                env!("CARGO_BIN_EXE_stilra-wallpaper"),
                &["--config", config_arg],
                &env,
            );
            let desktop = journey.until_frame("the next session's wallpaper", |frame| {
                frame.bgra != bare.bgra
            });
            journey.shot_frame("desktop-first", &desktop);
            assert!(
                shows(&desktop, greeter),
                "the desktop starts on the login screen's frame"
            );
        },
    );
}

stilra_journey::catalog!(
    WALLPAPER_SLIDESHOW,
    WALLPAPER_CUT,
    WALLPAPER_DEFAULT,
    WEBP_FOLDER,
    WALLPAPER_HANDOFF
);
