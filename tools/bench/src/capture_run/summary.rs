//! Nearest-rank summaries and the table rows bench-capture prints (byte-identical to the
//! Python script's f-strings).

use crate::common::Result;

/// Nearest-rank summary of samples (bench_session.stats).
pub struct Summary {
    pub p50: f64,
    pub p99: f64,
    pub max: f64,
}

/// Value at nearest rank `percentile` of the sorted samples.
pub fn nearest_rank<T: Copy + PartialOrd>(values: &[T], percentile: usize) -> Option<T> {
    let mut ordered = values.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    if ordered.is_empty() {
        return None;
    }

    Some(ordered[(ordered.len() * percentile).div_ceil(100) - 1])
}

pub fn stats(values: &[f64]) -> Result<Summary> {
    let rank = |percentile| nearest_rank(values, percentile).ok_or("no samples");

    Ok(Summary {
        p50: rank(50)?,
        p99: rank(99)?,
        max: rank(100)?,
    })
}

pub fn output_header() -> [&'static str; 2] {
    [
        "| Output | Source | Content | Buffer | Copy p50 µs | p99 µs | max µs |",
        "| --- | --- | --- | --- | ---: | ---: | ---: |",
    ]
}

pub fn copy_row(size: &str, source: &str, content: &str, kind: &str, row: &Summary) -> String {
    format!(
        "| {size} | {source} | {content} | {kind} | {:.0} | {:.0} | {:.0} |",
        row.p50, row.p99, row.max
    )
}

pub fn rotated_line(label: &str, case: &RotatedCase, row: &Summary) -> String {
    format!(
        "WM-1 rotated 90 {} {} pair={} capture={} {label} p50 {:.0} µs p99 {:.0} µs",
        case.size,
        case.kind,
        case.pair + 1,
        python_bool(case.capture),
        row.p50,
        row.p99
    )
}

/// One alternating pair member of the rotated mode.
pub struct RotatedCase<'a> {
    pub size: &'a str,
    pub kind: &'a str,
    pub pair: usize,
    pub capture: bool,
}

pub fn python_bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

pub fn ring_line(size: &str, pair: usize, border: bool, row: &Summary) -> String {
    format!(
        "Vulkan {size} pair={} border={} p50 {:.0} µs p99 {:.0} µs",
        pair + 1,
        python_bool(border),
        row.p50,
        row.p99
    )
}

pub fn per_output_line(size: &str, kind: &str, row: &Summary) -> String {
    format!(
        "WM-2 {size} {kind} copy p50 {:.0} µs p99 {:.0} µs",
        row.p50, row.p99
    )
}

pub fn locked_line(size: &str, row: &Summary) -> String {
    format!(
        "locked output {size}: copy p50 {:.1} µs, p99 {:.1} µs",
        row.p50, row.p99
    )
}

pub fn hdr_row(size: &str, captured: bool, compose: &Summary, frame: &Summary) -> String {
    let path = if captured {
        "fallback (captured)"
    } else {
        "copy"
    };

    format!(
        "| {size} | {path} | {:.0} | {:.0} | {:.0} | {:.0} |",
        compose.p50, compose.p99, frame.p50, frame.p99
    )
}

pub fn toggle_row(size: &str, on: bool, row: &Summary) -> String {
    let state = if on { "on" } else { "off" };

    format!("| {size} | {state} | {:.1} | {:.1} |", row.p50, row.p99)
}

pub fn cursor_only_row(size: &str, row: &Summary) -> String {
    format!(
        "| {size} | {:.1} | {:.1} | {:.1} |",
        row.p50, row.p99, row.max
    )
}

pub fn portal_row(case: &PortalCase, copy: &Summary, worker: &Summary) -> String {
    let cursor = if case.embedded { "embedded" } else { "hidden" };

    format!(
        "| {} | {} | {} | {cursor} | {:.0} | {:.0} | {:.0} | {:.0} | {:.0} |",
        case.size, case.content, case.stream, copy.p50, copy.p99, copy.max, worker.p50, worker.p99
    )
}

pub struct PortalCase<'a> {
    pub size: &'a str,
    pub content: &'a str,
    pub stream: &'a str,
    pub embedded: bool,
}

pub fn portal_window_row(size: &str, content: &str, copy: &Summary, worker: &Summary) -> String {
    format!(
        "| {size} | {content} | {:.0} | {:.0} | {:.0} | {:.0} |",
        copy.p50, copy.p99, worker.p50, worker.p99
    )
}

pub fn idle_row(size: &str, path: &str, wakeups: i64, pss_kib: i64) -> String {
    format!(
        "| {size} | {path} | {wakeups} | {:.1} |",
        pss_kib as f64 / 1024.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Summary {
        stats(&[10.4, 20.5, 30.5, 40.25, 2.5, 99.9, 1000.5, 7.0, 8.0, 9.0]).unwrap()
    }

    #[test]
    fn nearest_rank_matches_the_python_index_formula() {
        let values: Vec<f64> = (1..=10).map(f64::from).collect();

        assert_eq!(nearest_rank(&values, 50), Some(5.0));
        assert_eq!(nearest_rank(&values, 99), Some(10.0));
        assert_eq!(nearest_rank(&[5, 1, 3], 50), Some(3));
        assert_eq!(nearest_rank::<i64>(&[], 50), None);
    }

    #[test]
    fn copy_row_rounds_half_to_even_like_python() {
        let row = copy_row("1920x1080", "output", "full", "shm", &sample());

        assert_eq!(
            row,
            "| 1920x1080 | output | full | shm | 10 | 1000 | 1000 |"
        );
        assert_eq!(
            toggle_row("5120x1440", true, &stats(&[0.25, 2.5]).unwrap()),
            "| 5120x1440 | on | 0.2 | 2.5 |"
        );
    }

    #[test]
    fn lines_use_python_bool_words_and_one_based_pairs() {
        let case = RotatedCase {
            size: "1920x1080",
            kind: "shm",
            pair: 0,
            capture: false,
        };

        assert_eq!(
            rotated_line("copy", &case, &sample()),
            "WM-1 rotated 90 1920x1080 shm pair=1 capture=False copy p50 10 µs p99 1000 µs"
        );
        assert_eq!(
            ring_line("5120x1440", 7, true, &sample()),
            "Vulkan 5120x1440 pair=8 border=True p50 10 µs p99 1000 µs"
        );
    }

    #[test]
    fn table_rows_match_the_python_layout() {
        let (copy, worker) = (sample(), stats(&[3.0, 4.0]).unwrap());
        let case = PortalCase {
            size: "1920x1080",
            content: "typing",
            stream: "half",
            embedded: true,
        };

        assert_eq!(
            portal_row(&case, &copy, &worker),
            "| 1920x1080 | typing | half | embedded | 10 | 1000 | 1000 | 3 | 4 |"
        );
        assert_eq!(
            hdr_row("1920x1080", true, &copy, &worker),
            "| 1920x1080 | fallback (captured) | 10 | 1000 | 3 | 4 |"
        );
        assert_eq!(
            idle_row("1920x1080", "portal", 12, 5120),
            "| 1920x1080 | portal | 12 | 5.0 |"
        );
        assert_eq!(
            locked_line("1920x1080", &copy),
            "locked output 1920x1080: copy p50 10.4 µs, p99 1000.5 µs"
        );
    }

    #[test]
    fn empty_samples_are_an_error() {
        assert!(stats(&[]).is_err());
    }
}
