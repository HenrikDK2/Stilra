//! Interactive sequences. Keep every motion and probe when changing the pacing.
use super::{Input, Phase, Result, measure};
use std::time::Duration;

const BURSTS: usize = 6;
const STEP_MS: u64 = 70;
const RECOVERY_MS: u64 = 750;
const REVERSALS: [&str; 4] = [
    "Super+Tab",
    "Super+Shift+Tab",
    "Super+Shift+Right",
    "Super+Shift+Left",
];

/// Input traced to a client that commits on every event: keys, then a pointer sweep over the
/// echo client. `profiler.json` turns them into per-stage input latency gauges.
pub(super) fn echo(
    pid: u32,
    input: &mut Input,
    (launcher, session): &mut (
        &mut crate::stress_load::Launcher,
        &mut crate::session::Session,
    ),
    rounds: usize,
    phases: &mut Vec<Phase>,
) -> Result<()> {
    launcher.launch(session, crate::stress_load::Kind::Echo)?;
    launcher.wait_for_fillers();
    phases.push(measure("input echo", pid, input, |input| {
        let (w, h) = input.size;
        for _ in 0..rounds.max(1) {
            for letter in ["a", "s", "d", "f", "g", "h", "j", "k"] {
                input.tap(letter, 25)?;
            }
            for step in 0..24 {
                let (column, row) = (step % 8, step / 8);
                input.point(w * (2 * column + 1) / 16, h * (2 * row + 1) / 6)?;
                std::thread::sleep(Duration::from_millis(16));
            }
        }
        Ok(())
    })?);
    Ok(())
}

pub(super) fn animations(
    pid: u32,
    input: &mut Input,
    rounds: usize,
    phases: &mut Vec<Phase>,
) -> Result<()> {
    phases.push(measure("animations", pid, input, |input| {
        // Return from the overview to the first, most populated workspace.
        // Reversing before the default 180 ms retile ends retargets moving tiles.
        input.tap("Super+1", STEP_MS)?;
        input.tap("Super+Left", STEP_MS)?;
        for _ in 0..rounds {
            for _ in 0..BURSTS {
                for key in REVERSALS {
                    input.tap(key, STEP_MS)?;
                }
            }
        }
        Ok(())
    })?);
    phases.push(measure("animation recovery", pid, input, |_| {
        std::thread::sleep(Duration::from_millis(RECOVERY_MS));
        Ok(())
    })?);
    Ok(())
}

/// The compositor gives back the pages of client buffers between one and two sweeps after it
/// last read them (`PERIOD_NS` in stilra-wm's `shm/warm.rs`): 80 to 140 MiB after a quick run.
const PAGE_RELEASE_MS: u64 = 2 * 3000;
/// The final memory is read at the end of this phase, so it outlasts that release. When it
/// lasted two seconds, chance decided whether those pages still counted.
const FINAL_IDLE_MS: u64 = PAGE_RELEASE_MS;

/// Keep the default 1.6s focus hold and 150ms indicator fade in the
/// measured settle phase. Spawn-only runs have no animated focus trial.
pub(super) fn no_input(rounds: usize) -> [(&'static str, u64); 2] {
    let settle = if rounds == 0 { 750 } else { 2000 };
    [("settle", settle), ("idle", FINAL_IDLE_MS)]
}

enum Action {
    Key(String, u64),
    Point(i32, i32, u64),
    Drag(i32, i32),
}

/// One workspace's share of a round. Probe every key and keep the 8x3 sweep.
fn sequence((w, h): (i32, i32), workspace: usize, workspaces: usize, round: usize) -> Vec<Action> {
    use Action::*;
    let mut steps = vec![Key(format!("Super+{workspace}"), 80)];
    for row in 0..3 {
        for column in 0..8 {
            let x = w * (2 * column + 1) / 16;
            let y = h * (2 * row + 1) / 6;
            steps.push(Point(x, y, 16));
        }
    }
    for step in 0..4 {
        let left = (step + round).is_multiple_of(2);
        let side = if left { "Left" } else { "Right" };
        steps.push(Key(format!("Super+Shift+{side}"), 45));
        steps.push(Point(if left { w / 3 } else { w * 2 / 3 }, h / 2, 0));
    }
    let target = workspace % workspaces + 1;
    steps.extend([
        Key(format!("Super+Shift+{target}"), 80),
        Key("Super+Tab".into(), 100),
        Key("Super+Shift+Tab".into(), 100),
        Key("Super+F".into(), 100),
        Key("Super+F".into(), 100),
        Key("Super+T".into(), 90),
        Drag(w / 3, h / 3),
        Drag(w * 2 / 3, h / 2),
        Key("Super+T".into(), 90),
        Point(w / 2, h / 4, 0),
        Point(w / 2, h * 3 / 4, 0),
    ]);
    steps
}

pub(super) fn actions(
    pid: u32,
    input: &mut Input,
    workspaces: usize,
    rounds: usize,
) -> Result<Phase> {
    measure("actions", pid, input, |input| {
        for round in 0..rounds {
            for workspace in 1..=workspaces {
                play(input, workspace, workspaces, round)?;
            }
        }
        Ok(())
    })
}

fn play(input: &mut Input, workspace: usize, workspaces: usize, round: usize) -> Result<()> {
    for step in sequence(input.size, workspace, workspaces, round) {
        match step {
            Action::Key(combo, ms) => input.key(&combo, ms)?,
            Action::Point(x, y, ms) => {
                input.point(x, y)?;
                if ms > 0 {
                    std::thread::sleep(Duration::from_millis(ms));
                }
            }
            Action::Drag(x, y) => input.drag(x, y)?,
        }
    }
    Ok(())
}

#[test]
fn default_mixed_actions_and_rapid_reversals_fit_eighteen_seconds_of_pacing() {
    // Leave the rest of the minute for launch, input roundtrips, shell checks,
    // trials, idle and reporting. Never truncate a slow run to meet that target.
    // No host: the pacing budget is for the full mix, not one sized down to this machine.
    let options = super::parse_on(&[".".into()], None).unwrap();
    let [(_, settle), _] = no_input(options.rounds);
    assert!(
        settle > 1600 + 150,
        "idle includes the focus indicator fade"
    );
    for rounds in [0, options.rounds] {
        let [(_, settle), (_, idle)] = no_input(rounds);
        assert!(
            settle + idle > PAGE_RELEASE_MS + 500,
            "the final memory counts pages that are about to be released"
        );
    }
    let mut keys = 0;
    let mut probes = 0;
    let mut drags = 0;
    let mut ms = 0;
    for round in 0..options.rounds {
        for workspace in 1..=options.workspaces {
            for step in sequence((5120, 1440), workspace, options.workspaces, round) {
                match step {
                    Action::Key(_, delay) => {
                        keys += 1;
                        ms += delay;
                    }
                    Action::Point(_, _, delay) => {
                        probes += 1;
                        ms += delay;
                    }
                    Action::Drag(..) => drags += 1,
                }
            }
        }
    }
    assert_eq!((keys, probes, drags), (120, 300, 20));
    let reversals = options.rounds * BURSTS * REVERSALS.len();
    assert!(reversals >= 48);
    ms += (2 + reversals as u64) * STEP_MS + RECOVERY_MS;
    assert!(ms <= 18_000, "{ms} ms scheduled");
}
