//! What the compositor logged for one client (`wm-marks` in the session directory): the applied
//! first commit, the first frame callback and every dump write, all on the monotonic clock.

use super::phase::{Phase, parse_mark};
use std::fs;
use std::path::Path;

pub(super) struct Wm {
    pub applied: u64,
    pub callback: Option<u64>,
    pub dumps: Vec<u64>,
    /// `dump-wait:*` marks: when the wm began waiting for that reason.
    pub waits: Vec<(u64, String)>,
    /// Compositing passes: start and end.
    pub composes: Vec<(u64, u64)>,
    /// The renderer's pipeline build at wm start (shader JIT, cold on an empty Mesa cache).
    pub jit: Option<(u64, u64)>,
}

/// The marks of the client `owns` accepts, once its first commit was applied.
pub(super) fn read(file: &Path, owns: &dyn Fn(u32) -> bool) -> Option<Wm> {
    let text = fs::read_to_string(file).ok()?;
    let mut applied = None::<u64>;
    let mut callback = None::<u64>;
    let mut dumps = Vec::new();
    let mut waits = Vec::new();
    let mut starts = Vec::new();
    let mut composes = Vec::new();
    let mut device = None::<u64>;
    let mut jit = None::<(u64, u64)>;

    for mark in text.lines().filter_map(parse_mark) {
        let (name, pid) = mark.name.split_once('#').unwrap_or((&mark.name, ""));
        let mine = pid.parse().is_ok_and(owns);
        let keep = |slot: &mut Option<u64>| {
            *slot = Some(slot.map_or(mark.mono_ns, |t| t.min(mark.mono_ns)))
        };

        match name {
            "surface-applied" if mine => keep(&mut applied),
            "frame-callback" if mine => keep(&mut callback),
            "compose-start" => starts.push(mark.mono_ns),
            "compose-end" => {
                if let Some(start) = starts.pop() {
                    composes.push((start, mark.mono_ns));
                }
            }
            "vk-device" => device = device.or(Some(mark.mono_ns)),
            "vk-pipelines" if jit.is_none() => jit = device.map(|from| (from, mark.mono_ns)),
            "dump-written" => dumps.push(mark.mono_ns),
            wait if wait.starts_with("dump-wait:") => {
                waits.push((
                    mark.mono_ns,
                    wait.trim_start_matches("dump-wait:").to_owned(),
                ));
            }
            _ => {}
        }
    }

    Some(Wm {
        applied: applied?,
        callback,
        dumps,
        waits,
        composes,
        jit,
    })
}

/// Accepts the process `pid`.
pub(super) fn pid(pid: u32) -> impl Fn(u32) -> bool {
    move |other| other == pid
}

/// Accepts processes whose kernel name (`comm`, cut at 15 bytes) is that of `binary`.
pub(super) fn binary(binary: &str) -> impl Fn(u32) -> bool {
    let name: String = binary.chars().take(15).collect();

    move |pid| fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|comm| comm.trim() == name)
}

/// The wait after the applied commit that startup does not own, in order: the wm's frame
/// pacing to the first callback, the app's work after it up to its second commit, the wm's
/// settle until the dump is written, and the bench's polling until it saw the dump.
pub(super) fn settle(wm: &Wm, second_commit: Option<u64>, seen_ns: u64) -> Vec<Phase> {
    let called = wm.callback.map_or(wm.applied, |at| at.max(wm.applied));
    let worked = second_commit.map_or(called, |at| at.max(called));
    let dumped = wm
        .dumps
        .iter()
        .copied()
        .filter(|at| *at >= worked)
        .min()
        .unwrap_or(seen_ns)
        .min(seen_ns.max(worked));
    let row = |name: &str, from: u64, to: u64| Phase {
        name: name.to_owned(),
        wall_ms: to.saturating_sub(from) as f64 / 1e6,
        cpu_ms: None,
        mega: None,
    };

    let mut rows = vec![
        row("wm frame pacing", wm.applied, called),
        row("app after callback", called, worked),
    ];
    // The wm's blocker at each moment between the app's work and the dump.
    let mut waits = wm.waits.clone();
    waits.sort();
    let mut reason = waits
        .iter()
        .rfind(|(at, _)| *at <= worked)
        .map_or("idle", |(_, name)| name.as_str());
    let mut since = worked;

    for (at, name) in waits.iter().filter(|(at, _)| *at > worked && *at < dumped) {
        add(&mut rows, reason, since, *at);
        (since, reason) = (*at, name.as_str());
    }

    add(&mut rows, reason, since, dumped);

    // Compositing is idle time to the blocker list: show it apart.
    let composing: u64 = wm
        .composes
        .iter()
        .map(|(from, to)| (*to).min(dumped).saturating_sub((*from).max(worked)))
        .sum();

    if composing > 0 {
        rows.push(row("wm compose", 0, composing));

        if let Some(idle) = rows.iter_mut().find(|row| row.name == "wm waits: idle") {
            idle.wall_ms = (idle.wall_ms - composing as f64 / 1e6).max(0.0);
        }
    }
    rows.push(row("dump polling", dumped, seen_ns.max(dumped)));

    if let Some((from, to)) = wm.jit {
        rows.push(row("wm shader JIT (at wm start)", from, to));
    }

    rows
}

/// Adds the time `from..to` to the row `wm waits: reason`.
fn add(rows: &mut Vec<Phase>, reason: &str, from: u64, to: u64) {
    let name = match reason {
        "animation" | "ease" | "veil" => "designed animation (not a target)".to_owned(),
        "none" => "wm waits: idle".to_owned(),
        other => format!("wm waits: {other}"),
    };
    let ms = to.saturating_sub(from) as f64 / 1e6;

    match rows.iter_mut().find(|row| row.name == name) {
        Some(row) => row.wall_ms += ms,
        None => rows.push(Phase {
            name,
            wall_ms: ms,
            cpu_ms: None,
            mega: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settle_splits_in_order() {
        let wm = Wm {
            applied: 1_000_000,
            callback: Some(5_000_000),
            dumps: vec![2_000_000, 20_000_000],
            waits: vec![(6_000_000, "animation".into()), (14_000_000, "gpu".into())],
            composes: Vec::new(),
            jit: None,
        };
        let rows = settle(&wm, Some(8_000_000), 25_000_000);
        let ms: Vec<f64> = rows.iter().map(|row| row.wall_ms).collect();

        assert_eq!(ms, [4.0, 3.0, 6.0, 6.0, 5.0]);
    }
}
