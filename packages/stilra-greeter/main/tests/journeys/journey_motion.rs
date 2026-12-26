//! The greeter's entrance: content rises and fades in over the cover, then draws nothing;
//! and the backdrop a session published for its account.
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::time::Duration;
use stilra_journey::frame::ink;
use stilra_journey::{Control, Frame, Journey, Meta, Options, frame};

const GREETER_MOTION: Meta = Meta {
    name: "greeter_motion",
    risk: "The greeter content pops in, keeps drawing after it settles or ignores reduced motion",
    doc: "docs/usage/greeter.md#motion",
    paths: &[
        "packages/stilra-greeter/main/src",
        "libs/facade/lock-screen/src",
        "libs/toolkit/ui/dialogs/src/widgets/sign_in",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

const GREETER_BACKDROP: Meta = Meta {
    name: "greeter_backdrop",
    risk: "The login screen ignores the frame the account's last session published and shows \
           another picture than the desktop will start on",
    doc: "docs/usage/greeter.md#wallpaper",
    paths: &[
        "packages/stilra-greeter/main/src",
        "libs/facade/lock-screen/src/wallpaper.rs",
        "libs/toolkit/image/wallpaper/src/published.rs",
    ],
    replaces: "",
    ..Meta::DEFAULT
};

/// The card (avatar, name, field) at 800x600.
const CARD: [i32; 4] = [220, 190, 360, 220];
/// The avatar and the name, above the field with the caret.
const ACCOUNT: frame::Rect = [220, 190, 360, 100];

fn commits(journey: &mut Journey, greeter: usize) -> usize {
    journey
        .app(greeter)
        .log()
        .lines()
        .filter(|line| line.contains("wl_surface@") && line.contains(".commit()"))
        .count()
}

/// Checks that the greeter draws nothing but the clock's minute once its caret rests, which
/// blinks for the first ten seconds. Counts only settled frames: on a busy machine the frame
/// of a skip arrives after the skip returns.
fn assert_idle(journey: &mut Journey, greeter: usize, what: &str) {
    journey.advance(Duration::from_secs(12));
    journey.settle();
    let before = commits(journey, greeter);
    journey.advance(Duration::from_secs(2));
    journey.settle();
    let drawn = commits(journey, greeter) - before;
    assert!(drawn <= 1, "{what} is idle, but drew {drawn} times");
}

const WALLPAPER: &[u8] =
    include_bytes!("../../../../../libs/toolkit/image/tests/images/2x2-baseline.jpg");

fn run(animations: &str, wallpaper: bool, check: impl FnOnce(&mut Journey, usize)) {
    let options = Options {
        size: (800, 600),
        ..Options::default()
    };
    stilra_journey::run(&GREETER_MOTION, options, |journey| {
        let root = journey.root().to_owned();
        let sessions = root.join("share/wayland-sessions");
        std::fs::create_dir_all(&sessions).expect("wayland-sessions");
        std::fs::write(
            sessions.join("a.desktop"),
            "[Desktop Entry]\nType=Application\nName=A\nExec=true\n",
        )
        .expect("session entry");
        let data = format!(
            "{}:{}",
            root.join("share").display(),
            std::env::var("XDG_DATA_DIRS").unwrap_or_default()
        );
        let config = root.join("default-config");
        if wallpaper {
            let image = root.join("wallpaper.jpg");
            std::fs::write(&image, WALLPAPER).expect("wallpaper image");
            std::fs::write(
                &config,
                format!(
                    "wallpaper {{\n path = {}\n mode = fill\n}}\n",
                    image.display()
                ),
            )
            .expect("wallpaper config");
        }
        let greetd = root.join("greetd").display().to_string();
        journey.freeze_apps(true);
        let greeter = journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-greeter"),
            &[],
            &[
                ("GREETD_SOCK", &greetd),
                ("STILRA_GREETER_USERS", "journey"),
                ("XDG_DATA_DIRS", &data),
                ("STILRA_DEFAULT_CONFIG", &config.display().to_string()),
                ("WAYLAND_DEBUG", "client"),
                ("WM_TEST_ANIMATIONS", animations),
                ("WM_TEST_LATE_WALLPAPER", if wallpaper { "1" } else { "0" }),
            ],
        );
        journey.until("the greeter to draw", |journey| {
            journey.app(greeter).log().contains(".commit()")
        });
        check(journey, greeter);
    });
}

#[test]
fn greeter_motion() {
    run("on", false, |journey, greeter| {
        journey.frames(2);
        let first = journey.frame();
        journey.shot("enter-start");
        journey.frames(14);
        let middle = journey.frame();
        journey.shot("enter-middle");
        journey.freeze_apps(false);
        journey.advance(Duration::from_secs(2));
        let entered = journey.frame();
        assert_idle(journey, greeter, "a settled greeter");
        journey.shot("idle");
        let settled = journey.frame();
        assert_eq!(
            frame::max_difference(&entered, &settled, ACCOUNT),
            0,
            "the entrance ends within two seconds"
        );
        assert!(ink(&first, CARD) * 2 < ink(&settled, CARD), "starts hidden");
        assert!(ink(&middle, CARD) < ink(&settled, CARD), "grows in");
    });
}

/// Background colour clear of the content.
fn backdrop(frame: &Frame) -> [u8; 3] {
    frame.rgb(20, 300)
}

#[test]
fn greeter_crossfade() {
    run("on", true, |journey, greeter| {
        let gradient = backdrop(&journey.frame());
        let mut seen = vec![gradient];
        // The wallpaper loads on its own thread; step until it shows, then through the fade.
        journey.until("the wallpaper to arrive", |journey| {
            journey.frames(1);
            let color = backdrop(&journey.frame());
            seen.push(color);
            color != gradient
        });
        journey.shot("crossfade-first");
        for _ in 0..40 {
            journey.frames(1);
            seen.push(backdrop(&journey.frame()));
        }
        journey.shot("crossfade-end");
        journey.freeze_apps(false);
        journey.advance(Duration::from_secs(2));
        let settled = backdrop(&journey.frame());
        assert!(
            frame::distance(gradient, settled) > 12,
            "the wallpaper shows"
        );
        let between = seen
            .iter()
            .filter(|&&color| color != gradient && color != settled)
            .count();
        assert!(
            between >= 1,
            "the gradient eases into the wallpaper: {seen:?}"
        );
        assert_idle(journey, greeter, "a settled backdrop");
        assert_eq!(
            backdrop(&journey.frame()),
            settled,
            "the fade ends within two seconds"
        );
    });
}

#[test]
fn greeter_motion_reduced() {
    run("off", false, |journey, _| {
        journey.frames(2);
        let first = journey.frame();
        journey.freeze_apps(false);
        journey.advance(Duration::from_secs(1));
        let settled = journey.frame();
        assert!(
            ink(&first, CARD) * 10 > ink(&settled, CARD) * 9,
            "reduced motion shows the final frame at once"
        );
    });
}

/// The account the case runs as, so the greeter finds its uid and published frame.
fn own_account() -> String {
    let uid = stilra_sys::peercred::effective_uid().to_string();
    let passwd = std::fs::read_to_string("/etc/passwd").expect("passwd");

    passwd
        .lines()
        .find_map(|line| {
            let fields: Vec<_> = line.split(':').collect();
            (fields.get(2) == Some(&uid.as_str())).then(|| fields[0].to_owned())
        })
        .expect("the case's own account")
}

/// Store `image` as the frame the account's session published for `output`, as the backdrop
/// service writes it.
fn publish(state: &std::path::Path, output: &str, image: &stilra_image::Image) {
    let uid = stilra_sys::peercred::effective_uid();
    let account = state.join("backdrops").join(uid.to_string());
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&account)
        .expect("account directory");
    let bytes = stilra_image::published::encode(image).expect("encode");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(account.join(output))
        .expect("frame file");
    std::io::Write::write_all(&mut file, &bytes).expect("write the frame");
}

#[test]
fn greeter_backdrop() {
    stilra_journey::run(&GREETER_BACKDROP, Options::default(), |journey| {
        // The standard wallpaper as the desktop composes it for this output.
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../tools/fixtures/wallpaper.png"
        ))
        .expect("the standard wallpaper");
        let source = stilra_image::decode(&bytes).expect("decode");
        let (width, height) = (1280, 800);
        let pixels = stilra_image::render(
            Some(&source),
            width,
            height,
            stilra_image::Mode::Fill,
            stilra_image::published::DEFAULT_COLOR,
        )
        .expect("compose");
        let image = stilra_image::Image {
            width,
            height,
            pixels,
        };
        publish(&journey.root().join("state"), "WM-1", &image);

        let greetd = journey.root().join("greetd").display().to_string();
        let user = own_account();
        let greeter = journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-greeter"),
            &[],
            &[
                ("GREETD_SOCK", &greetd),
                ("STILRA_GREETER_USERS", &user),
                ("WAYLAND_DEBUG", "client"),
            ],
        );
        journey.until("the greeter to draw", |journey| {
            journey.app(greeter).log().contains(".commit()")
        });
        // The standard wallpaper's lilac light at the left, never the dark navy gradient.
        journey.until_frame("the published backdrop", |frame| {
            let [red, green, blue] = backdrop(frame);
            red > 60 && green > 60 && blue > 90
        });
        journey.advance(Duration::from_secs(2));
        journey.shot("greeter");
    });
}

stilra_journey::catalog!(GREETER_MOTION, GREETER_BACKDROP);
