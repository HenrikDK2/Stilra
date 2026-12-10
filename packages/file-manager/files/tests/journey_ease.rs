//! Files Compress dialog eases: the focus ring and the open format list fade through
//! in-between renderings under the stepped clock instead of snapping.

use std::os::unix::fs::PermissionsExt;

use stilra_journey::files_a;
use stilra_journey::files_b::settled;
use stilra_journey::{BUTTON_LEFT, Clock, Control, Frame, Input, Journey, Meta, Options, Pixels};

const DIALOG_EASE: Meta = Meta {
    name: "dialog_ease",
    risk: "The Compress dialog's focus ring or open-list fill snaps in one frame instead of \
           easing, or the eased control never reaches its settled look",
    doc: "docs/behavior/behavior-files.md#application-launching-and-menus",
    paths: &[
        "packages/file-manager/files/src/app/ops_ui",
        "libs/toolkit/ui/src/interact",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_transitions.py press_ease/dropdown_ease (case files-compress)",
};

const BUTTON_RIGHT: u32 = 273;

/// Summed channels of a region: any fade of a fill or a ring changes it.
fn level(frame: &Frame, rect: [i32; 4]) -> u64 {
    frame
        .pixels(rect)
        .map(|(_, _, p)| p.iter().map(|&c| u64::from(c)).sum::<u64>())
        .sum()
}

/// Runs `trigger`, then steps the frozen clock one vsync at a time (the app answers each)
/// until the region has settled on a level other than where it began. Returns the level
/// per step, the rest level first.
fn eased(
    journey: &mut Journey,
    app: usize,
    what: &str,
    rect: [i32; 4],
    trigger: impl FnOnce(&mut Journey),
) -> Vec<u64> {
    let mut seen = vec![level(&journey.frame(), rect)];
    trigger(journey);

    for _ in 0..120 {
        files_a::tick(journey, app);
        seen.push(level(&journey.frame(), rect));
        let end = seen.len();

        if end > 4
            && seen[end - 1] == seen[end - 2]
            && seen[end - 2] == seen[end - 3]
            && seen[end - 1] != seen[0]
        {
            break;
        }
    }

    let (start, finish) = (seen[0], *seen.last().expect("levels"));
    // Renderings that are neither the rest nor the settled look (a hover tint on the way
    // may overshoot either end, so no ordering is assumed).
    let mut middle: Vec<u64> = seen
        .iter()
        .copied()
        .filter(|&v| v != start && v != finish)
        .collect();
    middle.sort_unstable();
    middle.dedup();
    let between = middle.len();
    assert!(
        start != finish && between >= 1,
        "{what} snapped: {start} to {finish} with {between} in-between frames: {seen:?}"
    );

    seen
}

#[test]
fn dialog_ease() {
    stilra_journey::run(&DIALOG_EASE, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let folder = home.join("Ease");
        std::fs::create_dir_all(folder.join("d")).expect("folder");
        let archiver = home.join("archiver.sh");
        std::fs::write(&archiver, "#!/bin/sh\nexit 0\n").expect("archiver");
        std::fs::set_permissions(&archiver, std::fs::Permissions::from_mode(0o755)).expect("mode");
        let extra = format!(
            "files {{\n folders-first = yes\n archiver = {}\n}}\n",
            archiver.display()
        );
        let app = files_a::launch_animated(journey, env!("CARGO_BIN_EXE_files"), &folder, &extra);
        files_a::until_logged(journey, app, "files-idle");
        settled(journey);
        journey.input(Input::PointerTo { x: 600.0, y: 106.0 });
        journey.frames(1);

        for down in [true, false] {
            journey.input(Input::Button {
                code: BUTTON_RIGHT,
                down,
            });
        }

        files_a::until_logged(journey, app, "files-menu-ready");
        settled(journey);
        journey.shot("menu");

        for _ in 0..10 {
            journey.key("Down");
        }

        journey.key("Return");
        files_a::until_logged(journey, app, "files-compress-dialog");
        settled(journey);
        // Press the primary button (cancelled by releasing outside): its fill eases.
        journey.input(Input::PointerTo { x: 890.0, y: 493.0 });
        settled(journey);
        let press = eased(
            journey,
            app,
            "the pressed button",
            [836, 482, 108, 20],
            |j| {
                j.input(Input::Button {
                    code: BUTTON_LEFT,
                    down: true,
                });
            },
        );
        eprintln!("press {press:?}");
        journey.input(Input::PointerTo { x: 880.0, y: 600.0 });
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down: false,
        });
        settled(journey);
        let trigger = [888, 409, 36, 24];
        let open = eased(
            journey,
            app,
            "the opened format list trigger",
            trigger,
            |j| {
                files_a::click(j, 904, 421);
            },
        );
        eprintln!("open {open:?}");
        settled(journey);
        let close = eased(
            journey,
            app,
            "the closed format list trigger",
            trigger,
            |j| {
                files_a::click(j, 904, 421);
            },
        );
        eprintln!("close {close:?}");
    });
}

stilra_journey::catalog!(DIALOG_EASE);
