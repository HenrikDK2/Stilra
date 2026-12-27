//! Phase windows and unrounded CPU and wakeup deltas from the capture manifest.

use super::{Json, Result, Rows, table};

pub(super) type Window = (String, f64, f64);

pub(super) fn windows(phases: &Json, rows: &mut Rows) -> Result<Vec<Window>> {
    let list = phases.get("phases").items();
    if list.is_empty() {
        return Err("capture has no completed stress phases".into());
    }

    let raw = phases
        .get("schema_version")
        .as_f64()
        .is_some_and(|version| version >= 2.0);
    let mut visits = table::Visits::default();
    let mut windows = Vec::new();
    for (index, phase) in list.iter().enumerate() {
        let name = phase.get("name").as_str().filter(|name| !name.is_empty());
        let finite = |key| phase.get(key).as_f64().filter(|value| value.is_finite());
        let bounds = finite("start_ns")
            .zip(finite("end_ns"))
            .filter(|(start, end)| start < end);
        let Some((name, (start, end))) = name.zip(bounds) else {
            return Err(format!(
                "invalid capture phase {}: missing name or clock window",
                index + 1
            ));
        };

        let name = visits.name("", name);
        if raw {
            let wall = (end - start) / 1e9;
            if !wall.is_finite() {
                return Err(format!("invalid wall interval for {name}"));
            }

            update(rows, &name, "wm", phase, wall);
            rows.entry(("wm".into(), name.clone()))
                .or_default()
                .insert("wall_s", wall);
            for peer in phase.get("peers").items() {
                let process = peer
                    .get("name")
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .ok_or("phase contains a peer without a name")?;
                update(rows, &name, process, peer, wall);
            }
        }

        windows.push((name, start, end));
    }
    Ok(windows)
}

fn update(rows: &mut Rows, phase: &str, process: &str, sample: &Json, wall: f64) {
    let row = rows
        .entry((process.to_owned(), phase.to_owned()))
        .or_default();
    for (field, metric, divisor) in [("cpu_ns", "cpu_s", 1e9), ("wakeups", "wakeups_s", wall)] {
        row.remove(metric);
        if let Some(value) = sample
            .get(field)
            .as_f64()
            .filter(|value| value.is_finite() && *value >= 0.0)
        {
            row.insert(metric, value / divisor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_phase_capture_reads_whole_run_instructions_once() {
        let scratch = crate::fixture_io::Scratch::new("perf-capture").unwrap();
        let dir = scratch.path();
        std::fs::write(
            dir.join("stress.phases.json"),
            r#"{"phases":[
            {"name":"one","start_ns":1,"end_ns":2},
            {"name":"two","start_ns":3,"end_ns":4}
        ]}"#,
        )
        .unwrap();
        std::fs::write(dir.join("stress.md"), "").unwrap();
        std::fs::write(dir.join("frames.jsonl"), "").unwrap();
        std::fs::write(
            dir.join(crate::stress::instructions::FILE),
            "wm\t3000000000\npanel\t2000000000\n",
        )
        .unwrap();
        let capture = super::super::capture(dir).unwrap();
        assert_eq!(
            capture.rows[&("wm".into(), "all".into())]["instructions_g"],
            3.0
        );
        assert_eq!(
            capture.rows[&("panel".into(), "all".into())]["instructions_g"],
            2.0
        );
        assert!(!capture.rows.contains_key(&("panel".into(), "one".into())));
    }

    #[test]
    fn raw_phase_cpu_replaces_rounded_values_and_missing_samples() {
        let text = concat!(
            "| phase | wm CPU s |\n|---|---:|\n| run | 0.00 |\n| idle | 1.00 |\n",
            "| phase | CPU s | process |\n|---|---|---|\n| run | 0.00 | panel |\n",
            "| truncated |\n| idle | NaN | panel |\n"
        );
        let mut rows = table::parse(text);
        let phases = Json::parse(
            r#"{"schema_version":2,"phases":[
            {"name":"run","start_ns":1,"end_ns":2,"cpu_ns":2330000,
             "peers":[{"name":"panel","cpu_ns":1200000,"wakeups":0}]},
            {"name":"idle","start_ns":3,"end_ns":4,"cpu_ns":null,"peers":[]}
        ]}"#,
        )
        .unwrap();
        assert_eq!(windows(&phases, &mut rows).unwrap().len(), 2);
        assert_eq!(rows[&("wm".into(), "run".into())]["cpu_s"], 0.00233);
        assert!(!rows[&("wm".into(), "idle".into())].contains_key("cpu_s"));
        assert_eq!(rows[&("panel".into(), "run".into())]["wakeups_s"], 0.0);
        assert!(!rows[&("panel".into(), "idle".into())].contains_key("cpu_s"));
    }
}
