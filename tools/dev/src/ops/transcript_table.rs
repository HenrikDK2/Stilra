//! `transcript-stats` table: one row per session plus per-tier totals, with costs.

use super::transcript_stats::Stats;
use std::fmt::Write as _;

const PRICE_KEYS: [&str; 4] = [
    "input_tokens",
    "output_tokens",
    "cache_read_input_tokens",
    "cache_creation_input_tokens",
];

pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;

    if sorted.len() % 2 == 1 {
        sorted[middle]
    } else {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    }
}

/// Per-session summary: cost, calls, first-call context (K), refusals.
type Row = (Option<f64>, f64, f64, f64);

fn tier(stats: &Stats) -> String {
    let name = stats
        .models
        .most_common()
        .first()
        .map_or("?".to_string(), |m| m.0.clone());

    for family in ["opus", "sonnet", "haiku", "fable"] {
        if name.contains(family) {
            return family.into();
        }
    }

    name
}

fn cost(stats: &Stats, prices: &[(String, Vec<f64>)]) -> Option<f64> {
    let price = &prices
        .iter()
        .rev()
        .find(|(label, _)| *label == tier(stats))?
        .1;

    if stats.calls.is_empty() {
        return None;
    }

    let total: f64 = PRICE_KEYS
        .iter()
        .zip(price)
        .map(|(key, rate)| stats.usage.get(key) * rate)
        .sum();

    Some(total / 1e6)
}

fn tools_text(stats: &Stats) -> String {
    let ranked: Vec<String> = stats
        .tool_bytes
        .most_common()
        .into_iter()
        .take(3)
        .map(|(name, size)| format!("{name}:{:.0}K", size / 3.7e3))
        .collect();

    if ranked.is_empty() {
        "-".into()
    } else {
        ranked.join(" ")
    }
}

pub fn table(sessions: &[(String, Stats)], prices: &[(String, Vec<f64>)]) -> String {
    let mut out = format!(
        "{:<14} {:<7} {:>7} {:>5} {:>6} {:>5}  tools\n",
        "session", "tier", "cost$", "calls", "first", "refus"
    );
    let mut tiers: Vec<(String, Vec<Row>)> = Vec::new();

    for (name, stats) in sessions {
        let spent = cost(stats, prices);
        let refused = stats.refusals.total();
        let first = stats.calls.first().map_or(0.0, |c| c.context / 1e3);
        let label = tier(stats);
        let row = (spent, stats.calls.len() as f64, first, refused);

        match tiers.iter_mut().find(|t| t.0 == label) {
            Some(slot) => slot.1.push(row),
            None => tiers.push((label.clone(), vec![row])),
        }

        let shown = spent.map_or("n/a".to_string(), |s| format!("{s:.2}"));
        let short: String = name.chars().take(14).collect();
        let first_text = format!("{first:.0}K");
        let _ = writeln!(
            out,
            "{short:<14} {label:<7} {shown:>7} {:>5} {first_text:>6} {refused:>5}  {}",
            stats.calls.len(),
            tools_text(stats)
        );
    }

    out.push_str("per tier:\n");
    tiers.sort_by(|a, b| a.0.cmp(&b.0));

    for (label, rows) in &tiers {
        let costs: Vec<f64> = rows.iter().filter_map(|r| r.0).collect();

        let (total, middle) = if costs.is_empty() {
            ("n/a".to_string(), "n/a".to_string())
        } else {
            (
                format!("{:.2}", costs.iter().sum::<f64>()),
                format!("{:.2}", median(&costs)),
            )
        };
        let column = |index: usize| -> Vec<f64> {
            rows.iter().map(|r| [0.0, r.1, r.2, r.3][index]).collect()
        };

        let _ = writeln!(
            out,
            "  {label}: n={} cost {total} median {middle} calls {:.0} first {:.0}K refusals {}",
            rows.len(),
            median(&column(1)),
            median(&column(2)),
            column(3).iter().fold(0.0, |a, b| a + b)
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(model: &str, calls: usize, read: f64) -> Stats {
        let mut stats = Stats::default();
        stats.models.add(model, calls as f64);
        stats.usage.add("cache_read_input_tokens", read);
        stats.usage.add("output_tokens", 1000.0);
        stats.tool_bytes.add("Bash", 7400.0);

        for index in 0..calls {
            stats.calls.push(super::super::transcript_stats::Call {
                time: index as f64,
                context: 50_000.0,
            });
        }

        stats
    }

    #[test]
    fn table_rows_costs_and_tiers() {
        let sessions = vec![
            ("one".to_string(), session("claude-sonnet-5", 4, 1e6)),
            ("two".to_string(), session("claude-opus-5", 2, 0.0)),
        ];
        let prices = vec![("sonnet".to_string(), vec![2.5, 10.0, 0.10, 4.0])];
        let text = table(&sessions, &prices);

        assert!(
            text.contains("one            sonnet     0.11     4    50K     0  Bash:2K"),
            "{text}"
        );
        assert!(
            text.contains("two            opus        n/a     2    50K     0  Bash:2K"),
            "{text}"
        );
        assert!(
            text.contains("  opus: n=1 cost n/a median n/a calls 2 first 50K refusals 0"),
            "{text}"
        );
        assert!(
            text.contains("  sonnet: n=1 cost 0.11 median 0.11 calls 4 first 50K refusals 0"),
            "{text}"
        );
    }
}
