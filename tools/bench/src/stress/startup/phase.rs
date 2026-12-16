//! Per-phase split of one launch from the `startup-phase` marks the apps log.
//!
//! Each mark is a line `NAME MONO_NS PROCESS_CPU_NS INSTRUCTIONS|-` in the file named by
//! `STILRA_STARTUP_MARKS`. A phase is the stretch from the
//! previous mark (the bench's own spawn stamp for the first) to its mark; the stretch after the
//! last mark to the first mapped frame is the visible gap, `unaccounted`.

use std::fs;
use std::path::Path;

/// First phase: spawn to the app's entry point (exec, dynamic linking, runtime init).
pub(super) const EXEC: &str = "exec+ld.so";
/// Last row: whatever happens after the final mark until the frame is mapped.
pub(super) const GAP: &str = "unaccounted";
/// Last row after the app's first buffer commit: the compositor receiving and applying it.
pub(super) const MAPPED: &str = "commit→mapped";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Phase {
    pub name: String,
    pub wall_ms: f64,
    pub cpu_ms: f64,
    /// Million user instructions, where `perf_event_open` is allowed.
    pub mega: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    pub name: String,
    pub cpu_ns: u64,
    pub mono_ns: u64,
    pub instructions: Option<u64>,
}

/// The marks in `file`, in time order, first occurrence of each name.
pub(super) fn marks(file: &Path) -> Vec<Mark> {
    let text = fs::read_to_string(file).unwrap_or_default();
    let mut found: Vec<Mark> = text.lines().filter_map(parse_mark).collect();

    found.sort_by_key(|mark| mark.mono_ns);
    found.dedup_by(|later, earlier| later.name == earlier.name);

    found
}

/// When the compositor applied the first commit of process `pid` (monotonic ns), from its
/// `surface-applied#PID` marks.
pub(super) fn applied(file: &Path, pid: u32) -> Option<u64> {
    let text = fs::read_to_string(file).ok()?;
    let name = format!("surface-applied#{pid}");

    text.lines()
        .filter_map(parse_mark)
        .filter(|mark| mark.name == name)
        .map(|mark| mark.mono_ns)
        .min()
}

pub(super) fn parse_mark(line: &str) -> Option<Mark> {
    let mut fields = line.split_whitespace();
    let name = fields.next()?.trim_start_matches("startup:").to_owned();
    let (mono_ns, cpu_ns) = (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);

    Some(Mark {
        name,
        cpu_ns,
        mono_ns,
        instructions: fields.next()?.parse().ok(),
    })
}

/// Phases between `spawned_ns` and `mapped_ns` (both on the monotonic clock); `total_cpu_ns`
/// is the process CPU time at the first frame.
pub(super) fn split(
    spawned_ns: u64,
    mapped_ns: u64,
    total_cpu_ns: u64,
    marks: &[Mark],
) -> Vec<Phase> {
    let ms = |ns: u64| ns as f64 / 1e6;
    let (mut at, mut cpu, mut count) = (spawned_ns, 0, None::<u64>);
    let mut phases = Vec::new();
    let committed = marks
        .iter()
        .find(|mark| mark.name == "first-commit" && mark.mono_ns <= mapped_ns)
        .map(|mark| mark.mono_ns);
    let until = committed.unwrap_or(mapped_ns);

    for (index, mark) in marks
        .iter()
        .filter(|mark| mark.mono_ns <= until)
        .enumerate()
    {
        let name = if index == 0 { EXEC } else { &mark.name };
        // The entry mark's CPU time already includes exec and dynamic linking.
        let (wall, spent) = (
            mark.mono_ns.saturating_sub(at),
            mark.cpu_ns.saturating_sub(cpu),
        );

        let mega = mark
            .instructions
            .zip(count)
            .map(|(now, before)| now.saturating_sub(before) as f64 / 1e6);

        phases.push(Phase {
            name: name.to_owned(),
            wall_ms: ms(wall),
            cpu_ms: ms(spent),
            mega,
        });
        (at, cpu) = (mark.mono_ns.max(at), mark.cpu_ns.max(cpu));
        count = mark.instructions.or(count);
    }

    phases.push(Phase {
        name: if committed.is_some() { MAPPED } else { GAP }.to_owned(),
        wall_ms: ms(mapped_ns.saturating_sub(at)),
        cpu_ms: ms(total_cpu_ns.saturating_sub(cpu)),
        mega: None,
    });

    phases
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_parse_and_split_into_phases() {
        let mark = parse_mark("startup:config 2000000 700000 5000000").unwrap();

        assert_eq!(
            (
                mark.name.as_str(),
                mark.cpu_ns,
                mark.mono_ns,
                mark.instructions
            ),
            ("config", 700_000, 2_000_000, Some(5_000_000))
        );
        assert_eq!(parse_mark("main 1 2 -").unwrap().instructions, None);

        let marks = [
            Mark {
                name: "main".into(),
                cpu_ns: 400_000,
                mono_ns: 1_000_000,
                instructions: Some(0),
            },
            mark,
            Mark {
                name: "wayland".into(),
                cpu_ns: 900_000,
                mono_ns: 3_000_000,
                instructions: Some(7_000_000),
            },
        ];
        let phases = split(0, 10_000_000, 2_000_000, &marks);
        let names: Vec<_> = phases.iter().map(|phase| phase.name.as_str()).collect();

        assert_eq!(names, [EXEC, "config", "wayland", GAP]);
        assert_eq!(phases.iter().map(|phase| phase.wall_ms).sum::<f64>(), 10.0);
        assert_eq!(phases.iter().map(|phase| phase.cpu_ms).sum::<f64>(), 2.0);
        assert_eq!((phases[0].wall_ms, phases[3].wall_ms), (1.0, 7.0));
        assert_eq!((phases[1].mega, phases[2].mega), (Some(5.0), Some(2.0)));
    }
}
