//! The frame handed to the login screen: the wallpaper publishes exactly what it shows, the
//! next session's first wallpaper frame is that same picture, and the greeter's sign-in ends
//! on it, sharp, so the screen does not change at login.

use std::{fs, path::Path, sync::mpsc};
use stilra_fakes::greetd::{Greetd, Reply};
use stilra_image::published;
use stilra_journey::{Desktop, Frame, Journey, Meta, Options};

const WALLPAPER_HANDOFF: Meta = Meta {
    name: "wallpaper_handoff",
    risk: "the login screen shows another picture than the desktop's first frame: the frame \
           is not published, differs from the screen, or the next session starts elsewhere",
    doc: "docs/usage/greeter.md#wallpaper",
    paths: &[
        "packages/stilra-wallpaper/main",
        "packages/stilra-greeter/main/src",
        "libs/facade/lock-screen/src/sign_in/screen.rs",
        "libs/toolkit/image/wallpaper/src/published.rs",
        "libs/toolkit/image/wallpaper/src/shown.rs",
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

/// The account the case runs as, so the greeter finds its uid and published frame.
fn own_account() -> String {
    let uid = stilra_sys::peercred::effective_uid().to_string();
    let passwd = fs::read_to_string("/etc/passwd").expect("passwd");

    passwd
        .lines()
        .find_map(|line| {
            let fields: Vec<_> = line.split(':').collect();
            (fields.get(2) == Some(&uid.as_str())).then(|| fields[0].to_owned())
        })
        .expect("the case's own account")
}

/// Plays greetd: accept `user` with the password `test` and report the started session.
fn greetd(path: &Path, user: String) -> mpsc::Receiver<()> {
    let greetd = Greetd::bind(path).expect("bind the private greetd socket");
    let (started, receiver) = mpsc::channel();

    std::thread::spawn(move || {
        let mut conversation = greetd.accept().expect("the greeter connects");
        conversation
            .login_attempt(&user, "test", &Reply::Success)
            .expect("the accepted attempt");
        let _ = started.send(());
    });

    receiver
}

/// Signs in on the greeter and returns its final frame, once the blur has cleared.
fn sign_in(journey: &mut Journey, published: &stilra_image::Image, bare: &Frame) -> Frame {
    let user = own_account();
    let started = greetd(&journey.root().join("greetd"), user.clone());
    let socket = journey.root().join("greetd").display().to_string();
    let greeter = journey.launch_env(
        env!("CARGO_BIN_EXE_stilra-greeter"),
        &[],
        &[
            ("GREETD_SOCK", &socket),
            ("STILRA_GREETER_USERS", &user),
            ("WAYLAND_DEBUG", "client"),
        ],
    );
    journey.until("keyboard focus on the greeter", |journey| {
        let log = journey.app(greeter).log();
        log.lines()
            .any(|line| line.contains("<- wl_keyboard@") && line.contains(".enter, "))
    });
    let blurred = journey.until_frame("the blurred backdrop", |frame| {
        frame.bgra != bare.bgra && !shows(frame, published)
    });
    journey.shot_frame("greeter", &blurred);

    journey.text("test");
    journey.key("Return");
    let last = journey.until_frame("the sharp backdrop", |frame| shows(frame, published));
    journey.shot_frame("greeter-last", &last);
    journey.until("greetd to start the session", |_| {
        started.try_recv().is_ok()
    });
    assert!(journey.until_exit(greeter), "the greeter exits 0");

    last
}

#[test]
fn wallpaper_handoff() {
    let wallpaper = stilra_journey::wallpaper_app();
    let options = Options {
        // The standard config and wallpaper, but the case starts, publishes from and
        // restarts the wallpaper itself, then signs in on the greeter, so the harness must
        // not run another wallpaper.
        desktop: Desktop::Own("the case runs the wallpaper itself, twice, then the greeter"),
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
        // The greeter reads published frames from its own state directory.
        let (socket, store) = (
            journey.root().join("backdrop"),
            journey.root().join("state/backdrops"),
        );
        let socket_env = socket.to_str().expect("utf-8 path").to_owned();
        let env = [("STILRA_BACKDROP_SOCKET", socket_env.as_str())];
        let bare = journey.frame();

        let service = backdrop_service(&socket, &store);
        let config_arg = config.to_str().expect("utf-8 path");
        let wallpaper = wallpaper.to_str().expect("utf-8 path");
        let first = journey.launch_env(wallpaper, &["--config", config_arg], &env);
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
        assert!(output.ends_with("WM-1"), "{output}");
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
        let second = journey.launch_env(wallpaper, &["--config", config_arg], &env);
        let desktop = journey.until_frame("the next session's wallpaper", |frame| {
            frame.bgra != bare.bgra
        });
        journey.shot_frame("desktop-first", &desktop);
        assert!(
            shows(&desktop, greeter),
            "the desktop starts on the login screen's frame"
        );

        // The login screen, signing in: its final frame is the desktop's first.
        journey.app(second).kill();
        journey.until_frame("the wallpaper to go", |frame| frame.bgra == bare.bgra);
        let last = sign_in(journey, greeter, &bare);
        assert!(
            last.bgra == desktop.bgra,
            "the greeter's final frame is the desktop's first"
        );
    });
}

const GREETER_WALLPAPERS: Meta = Meta {
    name: "greeter_wallpapers",
    risk: "the login screen shows one monitor's wallpaper on another, or none on a monitor \
           that is plugged in",
    ..WALLPAPER_HANDOFF
};

/// The strongest channel in the middle of the 800x600 monitor in `column`.
fn strongest(frame: &Frame, column: usize) -> Option<usize> {
    let rgb = frame.rgb(column * 800 + 700, 500);
    let strongest = (0..3).max_by_key(|&channel| rgb[channel])?;
    let mut others = (0..3).filter(|&channel| channel != strongest);
    others
        .all(|channel| rgb[channel] + 25 < rgb[strongest])
        .then_some(strongest)
}

#[test]
fn greeter_wallpapers() {
    let options = Options {
        size: (800, 600),
        outputs: 3,
        desktop: Desktop::Own("only the login screen draws, with the account's own pictures"),
        ..Options::default()
    };
    stilra_journey::run(&GREETER_WALLPAPERS, options, |journey: &mut Journey| {
        let root = journey.root().to_owned();
        let store = root.join("state/backdrops");
        // The session showed red on WM-1 and green on WM-2, and never knew WM-3.
        let frames = [
            ("Stilra Virtual WM-1", 0xffdc_1414),
            ("Stilra Virtual WM-2", 0xff14_c814),
        ];
        for (monitor, color) in frames {
            let image = stilra_image::Image {
                width: 800,
                height: 600,
                pixels: vec![color; 800 * 600],
            };
            let socket = root.join(monitor.replace(' ', "-"));
            let service = backdrop_service(&socket, &store);
            published::publish(&socket, &published::name("", monitor, false), &image)
                .expect("publish");
            service.join().expect("the service stored the frame");
        }
        journey.ctl("output off WM-3").expect("unplugged");

        let user = own_account();
        let _started = greetd(&root.join("greetd"), user.clone());
        let socket = root.join("greetd").display().to_string();
        let greeter = env!("CARGO_BIN_EXE_stilra-greeter");
        let env = [("GREETD_SOCK", &*socket), ("STILRA_GREETER_USERS", &*user)];
        journey.launch_env(greeter, &[], &env);
        let frame = journey.until_frame("each monitor's own picture", |frame| {
            [0, 1].map(|column| strongest(frame, column)) == [Some(0), Some(1)]
        });
        journey.shot_frame("own", &frame);

        journey.ctl("output on WM-3").expect("plugged in");
        journey.until_frame("a picture on the new monitor", |frame| {
            frame.width == 2400
                && [0, 1].map(|column| strongest(frame, column)) == [Some(0), Some(1)]
                && strongest(frame, 2).is_some()
        });
        journey.ctl("output primary WM-2").expect("a new primary");
        journey.until_frame("the pictures to stay", |frame| {
            stilra_journey::lockgreet::clock(frame, 800)
                && [0, 1].map(|column| strongest(frame, column)) == [Some(0), Some(1)]
        });
    });
}

stilra_journey::catalog!(WALLPAPER_HANDOFF, GREETER_WALLPAPERS);
