//! The nearest-rank table of latency results (byte-identical to driver.py `table`).

use crate::common::json::Json;
use crate::stage::report::pretty;

const COLUMNS: [&str; 6] = ["n", "min", "p50", "p95", "p99", "max"];

/// Python `str()` of a JSON scalar.
fn py_str(value: &Json) -> String {
    match value {
        Json::Null => "None".into(),
        Json::Bool(flag) => if *flag { "True" } else { "False" }.into(),
        Json::Num(number) => number.to_string(),
        Json::Str(text) => text.clone(),
        other => other.write(),
    }
}

/// Python `repr()` of a `dict` of counts.
fn py_dict(value: &Json) -> String {
    let items: Vec<String> = value
        .fields()
        .iter()
        .map(|(key, count)| format!("'{key}': {}", py_str(count)))
        .collect();

    format!("{{{}}}", items.join(", "))
}

/// Text printed for a result: the table for latency results, indented JSON for the rest.
pub fn table(result: &Json) -> String {
    if matches!(result.get("metrics_ns"), Json::Null) {
        return pretty(result);
    }

    let mut out = String::from("nearest-rank, nanoseconds\n");
    out.push_str(&format!("{:<15}", "metric"));

    for name in COLUMNS {
        out.push_str(&format!("{name:>12}"));
    }

    out.push('\n');

    for (name, summary) in result.get("metrics_ns").fields() {
        out.push_str(&format!("{name:<15}"));

        for (_, value) in summary.fields() {
            out.push_str(&format!("{:>12}", py_str(value)));
        }

        out.push('\n');
    }

    out.push_str(&format!(
        "requested {} attempted {} failures {} malformed trace lines {}",
        py_str(result.get("requested")),
        py_str(result.get("attempted")),
        py_dict(result.get("failures")),
        py_str(result.get("malformed_lines")),
    ));

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_table_matches_the_python_layout() {
        let result = Json::parse(
            r#"{"metrics_ns": {"send_frame": {"n": 3, "min": 10, "p50": 20, "p95": 30,
            "p99": 30, "max": 30}, "dispatch": {"n": 0, "min": null, "p50": null,
            "p95": null, "p99": null, "max": null}}, "requested": 3, "attempted": 3,
            "failures": {"timeout": 2, "out_of_order": 1}, "malformed_lines": 0}"#,
        )
        .unwrap();
        let expected = [
            "nearest-rank, nanoseconds\n",
            "metric                    n         min         p50",
            "         p95         p99         max\n",
            "send_frame                3          10          20",
            "          30          30          30\n",
            "dispatch                  0        None        None",
            "        None        None        None\n",
            "requested 3 attempted 3 failures {'timeout': 2, 'out_of_order': 1} ",
            "malformed trace lines 0",
        ]
        .concat();

        assert_eq!(table(&result), expected);
    }

    #[test]
    fn other_results_print_indented_json() {
        let result = Json::parse(r#"{"a": {"b": [1, 2]}, "c": {}}"#).unwrap();

        assert_eq!(
            table(&result),
            "{\n  \"a\": {\n    \"b\": [\n      1,\n      2\n    ]\n  },\n  \"c\": {}\n}"
        );
    }
}
