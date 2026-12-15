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
    doc: "docs/usage/files.md#opening-files",
    paths: &[
        "packages/file-manager/files/src/app/ops_ui",
        "libs/toolkit/ui/src/interact",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "python journey files_transitions.py press_ease/dropdown_ease (case files-compress)",
};

const BUTTON_RIGHT: u32 = 273;

/// Summed channels of a region: any fade of a fill or a ring changes it.
fn level(frame: &Frame, rect: [i32; 4]) -> u64 {
    frame
        .pixels(rect)
        .map(|(_, _, p)| p.iter().map(|&c| u64::from(c)).sum::<u64>())
        .sum()
}

/// Vsync steps without a new app paint after which the eased control counts as settled
/// (equal levels across a shorter run can be a gap between two eased paints).
const QUIET_STEPS: usize = 4;

/// Quiet rounds (one frame of real time each, no wakeup) waited for the app to paint a
/// step, before taking it as having nothing to draw; busy rounds are capped at 20 times
/// that.
const PAINT_ROUNDS: u32 = 3;

/// Paints (`files-frame` trace lines) the app has logged so far.
fn paints(journey: &mut Journey, app: usize) -> usize {
    journey
        .app(app)
        .log()
        .lines()
        .filter(|line| line.starts_with("files-frame "))
        .count()
}

/// One vsync, then serves with the clock frozen until the app has painted for it and the
/// compositor holds that commit, or the app stays quiet (nothing to draw). Unlike
/// `files_a::tick`, an idle trace line from an unrelated wakeup does not end the wait:
/// the app would then paint while the next vsync is already running, so its frame
/// callback, and every eased paint, would come a step late. A starved app (still using
/// CPU) is waited for: the ease advances one vsync per step, so a step it misses is a
/// rendering the case never sees.
fn step(journey: &mut Journey, app: usize) -> usize {
    let before = paints(journey, app);
    journey.frames(1);
    let mut quiet = 0;
    let mut cpu = journey.app(app).cpu_ticks();

    // Rounds with a wakeup (the app or a helper still talking) or app CPU time do not
    // count as quiet.
    for _ in 0..PAINT_ROUNDS * 20 {
        if paints(journey, app) != before || quiet >= PAINT_ROUNDS {
            break;
        }

        let busy = journey.serve();
        let used = journey.app(app).cpu_ticks();
        quiet = if busy || used != cpu { 0 } else { quiet + 1 };
        cpu = used;
    }

    // Serve the commit that came with the paint.
    journey.until_still(0, |_| false);

    paints(journey, app)
}

/// Runs `trigger`, then steps the frozen clock one vsync at a time (the app paints each
/// while it eases) until the app stops painting with the region on a level other than
/// where it began. Returns the level per step, the rest level first. The app's clock is
/// frozen meanwhile: real time a loaded machine spends between steps would otherwise
/// finish the ease before its first paint.
fn eased(
    journey: &mut Journey,
    app: usize,
    what: &str,
    rect: [i32; 4],
    trigger: impl FnOnce(&mut Journey),
) -> Vec<u64> {
    journey.freeze_apps(true);
    let mut seen = vec![level(&journey.frame(), rect)];
    let mut painted = vec![paints(journey, app)];
    trigger(journey);

    for _ in 0..120 {
        painted.push(step(journey, app));
        seen.push(level(&journey.frame(), rect));
        let end = seen.len();

        if end > QUIET_STEPS
            && painted[end - QUIET_STEPS..]
                .iter()
                .all(|&n| n == painted[end - 1])
            && seen[end - QUIET_STEPS..]
                .iter()
                .all(|&v| v == seen[end - 1])
            && seen[end - 1] != seen[0]
        {
            break;
        }
    }

    journey.freeze_apps(false);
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

        // The folder ends with Compress, Share, Properties, Move to Trash.
        journey.key("End");
        for _ in 0..3 {
            journey.key("Up");
        }

        journey.key("Return");
        files_a::until_logged(journey, app, "files-compress-dialog");
        settled(journey);
        // Press the primary button (cancelled by releasing outside): its fill eases.
        journey.input(Input::PointerTo { x: 914.0, y: 521.0 });
        settled(journey);
        let press = eased(
            journey,
            app,
            "the pressed button",
            [860, 510, 108, 20],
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
        let trigger = [912, 405, 36, 24];
        let open = eased(
            journey,
            app,
            "the opened format list trigger",
            trigger,
            |j| {
                files_a::click(j, 928, 417);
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
                files_a::click(j, 928, 417);
            },
        );
        eprintln!("close {close:?}");
    });
}

stilra_journey::catalog!(DIALOG_EASE);
