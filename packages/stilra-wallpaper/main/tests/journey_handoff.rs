//! The frame handed to the login screen: the wallpaper publishes exactly what it shows, and
//! the next session's first wallpaper frame is that same picture.

use std::{fs, path::Path};
use stilra_image::published;
use stilra_journey::{Desktop, Frame, Journey, Meta, Options};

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
    let options = Options {
        // The standard config and wallpaper, but the case starts, publishes from and
        // restarts the wallpaper itself, so the harness must not run another one.
        desktop: Desktop::Own("the case runs the wallpaper itself, twice"),
        ..Options::default()
    };
    stilra_journey::run(&WALLPAPER_HANDOFF, options, |journey: &mut Journey| {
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
    });
}

stilra_journey::catalog!(WALLPAPER_HANDOFF);
