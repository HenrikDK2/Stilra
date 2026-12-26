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
    pub cpu_ms: Option<f64>,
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
pub(super) fn marks(file: &Path) -> Result<Vec<Mark>, String> {
    let text = fs::read_to_string(file).map_err(|error| error.to_string())?;
    if !text.ends_with('\n') {
        return Err("empty or incomplete startup marks".into());
    }

    let mut found = text
        .lines()
        .enumerate()
        .map(|(index, line)| {
            parse_mark(line).ok_or_else(|| format!("invalid startup mark on line {}", index + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    found.sort_by_key(|mark| mark.mono_ns);
    let mut seen = std::collections::HashSet::new();
    found.retain(|mark| seen.insert(mark.name.clone()));

    Ok(found)
}

pub(super) fn parse_mark(line: &str) -> Option<Mark> {
    let mut fields = line.split_whitespace();
    let name = fields.next()?.trim_start_matches("startup:").to_owned();
    let (mono_ns, cpu_ns) = (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);

    let instructions = match fields.next()? {
        "-" => None,
        value => Some(value.parse().ok()?),
    };
    (fields.next().is_none() && !name.is_empty()).then_some(Mark {
        name,
        cpu_ns,
        mono_ns,
        instructions,
    })
}

/// Phases between `spawned_ns` and `mapped_ns` (both on the monotonic clock); `total_cpu_ns`
/// is the process CPU time at the first frame.
pub(super) fn split(
    spawned_ns: u64,
    mapped_ns: u64,
    total_cpu_ns: Option<u64>,
    marks: &[Mark],
) -> Vec<Phase> {
    let ms = |ns: u64| ns as f64 / 1e6;
    let (mut at, mut cpu, mut count) = (spawned_ns, 0, None::<u64>);
    let mut phases = Vec::new();
    let committed = marks
        .iter()
        .find(|mark| {
            mark.name == "first-commit" && (spawned_ns..=mapped_ns).contains(&mark.mono_ns)
        })
        .map(|mark| mark.mono_ns);
    let until = committed.unwrap_or(mapped_ns);

    for (index, mark) in marks
        .iter()
        .filter(|mark| (spawned_ns..=until).contains(&mark.mono_ns))
        .enumerate()
    {
        let name = if index == 0 && mark.name == "main" {
            EXEC
        } else {
            &mark.name
        };

        // The entry mark's CPU time already includes exec and dynamic linking.
        let (wall, spent) = (
            mark.mono_ns.saturating_sub(at),
            mark.cpu_ns.checked_sub(cpu),
        );

        let mega = mark
            .instructions
            .zip(count)
            .and_then(|(now, before)| now.checked_sub(before))
            .map(|delta| delta as f64 / 1e6);

        phases.push(Phase {
            name: name.to_owned(),
            wall_ms: ms(wall),
            cpu_ms: spent.map(ms),
            mega,
        });
        (at, cpu) = (mark.mono_ns.max(at), mark.cpu_ns.max(cpu));
        count = mark.instructions;
    }

    phases.push(Phase {
        name: if committed.is_some() { MAPPED } else { GAP }.to_owned(),
        wall_ms: ms(mapped_ns.saturating_sub(at)),
        cpu_ms: total_cpu_ns
            .and_then(|total| total.checked_sub(cpu))
            .map(ms),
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
        let phases = split(0, 10_000_000, Some(2_000_000), &marks);
        let names: Vec<_> = phases.iter().map(|phase| phase.name.as_str()).collect();

        assert_eq!(names, [EXEC, "config", "wayland", GAP]);
        assert_eq!(phases.iter().map(|phase| phase.wall_ms).sum::<f64>(), 10.0);
        assert_eq!(
            phases.iter().filter_map(|phase| phase.cpu_ms).sum::<f64>(),
            2.0
        );
        assert_eq!((phases[0].wall_ms, phases[3].wall_ms), (1.0, 7.0));
        assert_eq!((phases[1].mega, phases[2].mega), (Some(5.0), Some(2.0)));
    }
}
