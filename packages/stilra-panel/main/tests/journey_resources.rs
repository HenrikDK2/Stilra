//! The dashboard shows CPU and RAM use read from the kernel counters: primed while the
//! dashboard is closed, new readings repaint, a wider number widens its slot.

use std::path::Path;
use stilra_journey::frame::{self, Rect};
use stilra_journey::panel::{click, panel_control};
use stilra_journey::{BUTTON_LEFT, Frame, Journey, Meta, Options, Pixels};

const PANEL_RESOURCES: Meta = Meta {
    name: "panel_resources",
    risk: "the dashboard reads CPU and RAM only after it opens, never refreshes them, shows \
           the wrong number, or does not widen its slot for a wider number",
    doc: "docs/usage/panel.md#system-controls",
    paths: &["packages/stilra-panel/main", "packages/stilra-panel/system"],
    replaces: "python journey panel_resources.py (CPU and RAM readings; battery states and \
                tray service switches need the system-bus fixtures, not ported)",
    ..Meta::DEFAULT
};

const CHEVRON: (i32, i32) = (36, 716);
const CPU: Rect = [118, 650, 30, 24];
const RAM: Rect = [160, 650, 48, 24];
/// The whole reading pill: its right edge moves when a number gets wider.
const PILL: Rect = [94, 650, 220, 26];

/// Writes a counter file the way the kernel presents it: whole, never half-written.
fn counter(directory: &Path, name: &str, contents: &str) {
    let update = directory.join(format!("{name}.new"));
    std::fs::write(&update, contents).expect("write the counter");
    std::fs::rename(&update, directory.join(name)).expect("replace the counter");
}

fn cpu(directory: &Path, busy: u32, idle: u32) {
    // Guest time is already counted in user time.
    counter(
        directory,
        "stat",
        &format!("cpu  {busy} 0 0 {idle} 0 0 0 0 {busy} 0\n"),
    );
}

fn memory(directory: &Path, used_percent: u32) {
    counter(
        directory,
        "meminfo",
        &format!(
            "MemTotal: 10000 kB\nMemAvailable: {} kB\n",
            10_000 - used_percent * 100
        ),
    );
}

/// Left and right edge of the bright glyph ink inside `area`, if any.
fn ink(frame: &Frame, area: Rect) -> Option<(i32, i32)> {
    frame
        .pixels(area)
        .filter(|&(_, _, [r, g, b]): &(i32, i32, [u8; 3])| r.min(g).min(b) > 150)
        .map(|(x, _, _)| x)
        .fold(None, |edges, x| match edges {
            None => Some((x, x)),
            Some((left, right)) => Some((left.min(x), right.max(x))),
        })
}

fn differs(frame: &Frame, from: &Frame, area: Rect) -> bool {
    frame::max_difference(frame, from, area) > 60
}

#[test]
fn panel_resources() {
    let options = Options {
        config: panel_control(),
        ..Options::default()
    };

    stilra_journey::run(&PANEL_RESOURCES, options, |journey: &mut Journey| {
        let directory = journey.home().join("panel-proc");
        std::fs::create_dir_all(&directory).expect("create the counter directory");
        cpu(&directory, 0, 100);
        memory(&directory, 99);
        let panel = journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-panel"),
            &[],
            &[
                ("WM_TEST_PANEL_PROC", &directory.display().to_string()),
                // Product timeouts divided: the one-second refresh runs in 100 ms.
                ("WM_TEST_TIME_SCALE", "10"),
            ],
        );
        journey.until("the panel", |j| j.layer("panel").is_some());
        journey.until_frame("the rail chevron", |f| ink(f, [24, 704, 24, 24]).is_some());

        // The panel takes its CPU baseline when the pointer approaches the tray, so rest the
        // pointer there first; then the counters move while the dashboard is closed and it
        // opens on a number. The baseline stays valid for one second of the panel's time:
        // frozen, only the stepped frames spend it, not however long a slow host takes.
        journey.freeze_apps(true);
        journey.pointer_to(f64::from(CHEVRON.0), f64::from(CHEVRON.1));
        journey.frames(20);
        cpu(&directory, 9, 191);
        journey.frames(60);
        click(journey, CHEVRON, BUTTON_LEFT);
        let first = journey.until_frame("CPU and RAM readings", |f| {
            ink(f, CPU).is_some_and(|(left, right)| right - left > 6)
                && ink(f, RAM).is_some_and(|(left, right)| right - left > 20)
        });
        let (cpu_left, _) = ink(&first, CPU).expect("a CPU reading");
        let (_, pill_right) = ink(&first, PILL).expect("the readings");
        let ram = ink(&first, RAM).expect("a RAM reading");

        // New counters repaint both readings.
        cpu(&directory, 17, 283);
        memory(&directory, 98);
        let steady = journey.until_frame("new readings", |f| {
            differs(f, &first, CPU) && differs(f, &first, RAM)
        });
        assert!(
            ink(&steady, CPU).is_some_and(|edges| edges.0.abs_diff(cpu_left) <= 2),
            "the CPU reading keeps its left edge"
        );
        assert!(
            ink(&steady, RAM).is_some_and(|edges| edges.0.abs_diff(ram.0) <= 2),
            "the RAM reading keeps its left edge"
        );

        // Two digits, then three, widen the CPU number each time.
        cpu(&directory, 27, 373);
        let two = journey.until_frame("a two-digit CPU reading", |f| {
            ink(f, PILL).is_some_and(|(_, right)| right > pill_right)
        });
        let (_, two_right) = ink(&two, PILL).expect("the readings");
        cpu(&directory, 127, 373);
        let busy = journey.until_frame("a three-digit CPU reading", |f| {
            ink(f, PILL).is_some_and(|(_, right)| right > two_right)
        });
        assert!(
            ink(&busy, CPU).is_some_and(|(left, _)| left.abs_diff(cpu_left) <= 2),
            "the CPU reading keeps its left edge as it widens"
        );
        assert!(
            journey.app(panel).exited().is_none(),
            "the panel keeps running"
        );
    });
}

stilra_journey::catalog!(PANEL_RESOURCES);
