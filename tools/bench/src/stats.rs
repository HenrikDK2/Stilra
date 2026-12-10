//! Summary statistics and the one-line JSON rows the benchmarks print.

/// Median with Python `statistics.median` semantics: mean of the two middle values when even.
pub fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;

    if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    }
}

/// Value at `int(fraction * len)` of the sorted data, clamped to the last element.
pub fn percentile(values: &[f64], fraction: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let index = (fraction * sorted.len() as f64) as usize;

    sorted[index.min(sorted.len() - 1)]
}

/// One JSON object in `json.dumps` layout (`", "` and `": "` separators), keys in insertion order.
#[derive(Default)]
pub struct Row(Vec<(String, String)>);

impl Row {
    pub fn text(mut self, key: &str, value: &str) -> Self {
        self.0
            .push((key.into(), format!("\"{}\"", value.replace('"', "\\\""))));
        self
    }

    pub fn int(mut self, key: &str, value: i64) -> Self {
        self.0.push((key.into(), value.to_string()));
        self
    }

    pub fn float(mut self, key: &str, value: f64) -> Self {
        self.0.push((key.into(), format!("{value:?}")));
        self
    }

    pub fn flag(mut self, key: &str, value: bool) -> Self {
        self.0.push((key.into(), value.to_string()));
        self
    }

    pub fn render(&self) -> String {
        let body: Vec<String> = self
            .0
            .iter()
            .map(|(k, v)| format!("\"{k}\": {v}"))
            .collect();
        format!("{{{}}}", body.join(", "))
    }

    pub fn print(&self) {
        println!("{}", self.render());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_and_percentile_follow_python() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0], 0.99), 4.0);
        assert_eq!(percentile(&[1.0, 2.0, 3.0, 4.0], 0.5), 3.0);
    }

    #[test]
    fn row_matches_json_dumps_layout() {
        let row = Row::default()
            .text("a", "x")
            .int("b", 2)
            .float("c", 1.5)
            .flag("d", true);
        assert_eq!(row.render(), r#"{"a": "x", "b": 2, "c": 1.5, "d": true}"#);
    }
}
