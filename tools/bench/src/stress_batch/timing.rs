//! Wall time of the batch's runs, from the `seconds` each design row records.

pub fn section(times: &[(String, Option<f64>)]) -> Vec<String> {
    let known: Vec<f64> = times.iter().filter_map(|(_, s)| *s).collect();
    if known.is_empty() {
        return Vec::new();
    }
    let total: f64 = known.iter().sum();
    let longest = known.iter().copied().fold(0.0, f64::max);
    let each: Vec<String> = times
        .iter()
        .map(|(label, s)| s.map_or(format!("{label} -"), |s| format!("{label} {s:.0} s")))
        .collect();
    vec![
        "## Run times".into(),
        format!(
            "{} runs timed: {:.1} min in total, {:.0} s on average, {:.0} s the longest.",
            known.len(),
            total / 60.0,
            total / known.len() as f64,
            longest
        ),
        String::new(),
        each.join(", "),
        String::new(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_the_recorded_runs_and_skips_unknown_ones() {
        let times = [
            ("run-001".to_owned(), Some(120.0)),
            ("run-002".to_owned(), None),
            ("run-003".to_owned(), Some(180.0)),
        ];
        let md = section(&times).join("\n");
        assert!(md.contains("2 runs timed: 5.0 min in total, 150 s on average, 180 s the longest"));
        assert!(md.contains("run-001 120 s, run-002 -, run-003 180 s"));
        assert!(section(&[("run-001".into(), None)]).is_empty());
    }
}
