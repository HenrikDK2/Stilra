//! The greeter's entrance: content rises and fades in over the cover, then draws nothing.
use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, frame};

const GREETER_MOTION: Meta = Meta {
    name: "greeter_motion",
    risk: "The greeter content pops in, keeps drawing after it settles or ignores reduced motion",
    doc: "docs/usage/greeter.md#motion",
    paths: &[
        "packages/greeter/stilra-greeter/src",
        "libs/facade/lock-screen/src",
        "libs/toolkit/ui/src/widgets/sign_in",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "",
};

/// The card (avatar, name, field) at 800x600.
const CARD: [i32; 4] = [220, 190, 360, 220];

fn ink(frame: &Frame, area: [i32; 4]) -> usize {
    let corner = frame.rgb((area[0] + 2) as usize, (area[1] + 2) as usize);

    (area[2] * area[3]) as usize - frame.count(area, corner, 14)
}

fn commits(journey: &mut Journey, greeter: usize) -> usize {
    journey
        .app(greeter)
        .log()
        .lines()
        .filter(|line| line.contains("wl_surface@") && line.contains(".commit()"))
        .count()
}

const WALLPAPER: &[u8] =
    include_bytes!("../../../../libs/toolkit/image/tests/images/2x2-baseline.jpg");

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
        journey.advance(std::time::Duration::from_secs(2));
        let before = commits(journey, greeter);
        journey.advance(std::time::Duration::from_secs(2));
        // At most the clock's minute tick.
        assert!(
            commits(journey, greeter) <= before + 1,
            "a settled greeter is idle"
        );
        journey.shot("idle");
        let settled = journey.frame();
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
        journey.advance(std::time::Duration::from_secs(2));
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
        let before = commits(journey, greeter);
        journey.advance(std::time::Duration::from_secs(2));
        assert!(
            commits(journey, greeter) <= before + 1,
            "a settled backdrop is idle"
        );
    });
}

#[test]
fn greeter_motion_reduced() {
    run("off", false, |journey, _| {
        journey.frames(2);
        let first = journey.frame();
        journey.freeze_apps(false);
        journey.advance(std::time::Duration::from_secs(1));
        let settled = journey.frame();
        assert!(
            ink(&first, CARD) * 10 > ink(&settled, CARD) * 9,
            "reduced motion shows the final frame at once"
        );
    });
}

stilra_journey::catalog!(GREETER_MOTION);
