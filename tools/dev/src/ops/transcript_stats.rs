//! Token-flow statistics of one Claude Code session transcript (jsonl): the numbers behind
//! `transcript-stats` (calls, usage, tool result sizes, refusals, reminders, resident classes).

use super::pyjson;
use crate::common::json::Json;

/// Ordered counter: insertion order breaks ties, as Python's `Counter.most_common` does.
#[derive(Clone, Default)]
pub struct Counter(pub Vec<(String, f64)>);

impl Counter {
    pub fn add(&mut self, key: &str, amount: f64) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 += amount,
            None => self.0.push((key.to_string(), amount)),
        }
    }

    pub fn get(&self, key: &str) -> f64 {
        self.0.iter().find(|(k, _)| k == key).map_or(0.0, |s| s.1)
    }

    pub fn total(&self) -> f64 {
        self.0.iter().fold(0.0, |sum, s| sum + s.1)
    }

    pub fn most_common(&self) -> Vec<(String, f64)> {
        let mut rows = self.0.clone();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1));

        rows
    }
}

pub struct Call {
    pub time: f64,
    pub context: f64,
}

#[derive(Default)]
pub struct Stats {
    pub calls: Vec<Call>,
    pub usage: Counter,
    pub out: Counter,
    pub tools: Counter,
    pub tool_bytes: Counter,
    pub results: Vec<(usize, String, String)>,
    pub refusals: Counter,
    pub refusal_bytes: Counter,
    pub reminders: Counter,
    pub reminder_bytes: Counter,
    pub snapshots: Vec<(f64, Counter)>,
    pub models: Counter,
}

/// Like [`size`], with a missing value counting as the empty string.
fn size_of(value: &Json) -> usize {
    if matches!(value, Json::Null) {
        0
    } else {
        size(value)
    }
}

/// Python's `len(json.dumps(value))` for non-strings, `len(value)` for strings.
pub fn size(value: &Json) -> usize {
    match value {
        Json::Str(text) => text.chars().count(),
        other => pyjson::dumps(other, None, false).chars().count(),
    }
}

fn blocks(message: &Json) -> Vec<Json> {
    match message.get("content") {
        Json::Arr(items) => items.clone(),
        Json::Null => Vec::new(),
        text => vec![Json::Obj(vec![
            ("type".into(), Json::Str("text".into())),
            ("text".into(), text.clone()),
        ])],
    }
}

/// Seconds since the epoch of an ISO-8601 stamp (`Z` or `+hh:mm`).
pub fn stamp(text: &str) -> f64 {
    let number = |range: std::ops::Range<usize>| {
        text.get(range)
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    };

    let (year, month, day) = (number(0..4), number(5..7), number(8..10));
    let (hour, minute, second) = (number(11..13), number(14..16), number(17..19));
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted - era * 400;
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let rest = text.get(19..).unwrap_or("");
    let fraction = rest
        .strip_prefix('.')
        .map(|f| {
            f.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|digits| format!("0.{digits}").parse::<f64>().ok())
        .unwrap_or(0.0);
    let zone = rest.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());

    let offset = match (zone.get(..1), zone.get(1..3), zone.get(4..6)) {
        (Some(sign @ ("+" | "-")), Some(h), Some(m)) => {
            let seconds = h.parse::<i64>().unwrap_or(0) * 3600 + m.parse::<i64>().unwrap_or(0) * 60;

            if sign == "+" { seconds } else { -seconds }
        }
        _ => 0,
    };

    #[expect(clippy::cast_precision_loss, reason = "epoch seconds fit a float")]
    let whole = (days * 86_400 + hour * 3600 + minute * 60 + second - offset) as f64;

    whole + fraction
}

fn refusal_key(text: &str) -> Option<String> {
    let head: String = text.chars().take(200).collect();

    ["Blocked:", "Stop hook", "PreToolUse", "PostToolUse"]
        .iter()
        .any(|p| head.contains(p))
        .then(|| text.chars().take(60).collect())
}

fn assistant(
    stats: &mut Stats,
    seen: &mut Vec<String>,
    resident: &mut Counter,
    uses: &mut Vec<(String, (String, String))>,
    row: &Json,
) {
    let message = row.get("message");
    let usage = message.get("usage");
    let number = |name: &str| usage.get(name).as_f64().unwrap_or(0.0);
    let key = message
        .get("id")
        .as_str()
        .or(row.get("uuid").as_str())
        .unwrap_or("")
        .to_string();

    if !seen.contains(&key) {
        seen.push(key);
        stats
            .models
            .add(message.get("model").as_str().unwrap_or("?"), 1.0);
        let context = number("input_tokens")
            + number("cache_read_input_tokens")
            + number("cache_creation_input_tokens");
        stats.calls.push(Call {
            time: stamp(row.get("timestamp").as_str().unwrap_or("")),
            context,
        });
        stats.snapshots.push((context, resident.clone()));

        for name in [
            "input_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
            "output_tokens",
        ] {
            stats.usage.add(name, number(name));
        }

        stats.usage.add(
            "thinking_tokens",
            usage
                .get("output_tokens_details")
                .get("thinking_tokens")
                .as_f64()
                .unwrap_or(0.0),
        );
    }

    for block in blocks(message) {
        let text = match block.get("text") {
            Json::Null => block.get("input"),
            text => text,
        };

        resident.add("assistant output", size_of(text) as f64);

        match block.get("type").as_str() {
            Some("thinking") => stats
                .out
                .add("thinking_chars", size_of(block.get("thinking")) as f64),
            Some("text") => stats
                .out
                .add("text_chars", size_of(block.get("text")) as f64),
            Some("tool_use") => {
                let name = block.get("name").as_str().unwrap_or("?").to_string();
                stats.tools.add(&name, 1.0);

                let input_size = match block.get("input") {
                    Json::Null => 2,
                    other => size(other),
                };

                stats
                    .out
                    .add(&format!("input_chars:{name}"), input_size as f64);
                let input = pyjson::dumps(block.get("input"), None, false);
                let id = block.get("id").as_str().unwrap_or("").to_string();
                uses.push((id, (name, input.chars().take(100).collect())));
            }
            _ => {}
        }
    }
}

fn user(
    stats: &mut Stats,
    resident: &mut Counter,
    uses: &[(String, (String, String))],
    row: &Json,
) {
    for block in blocks(row.get("message")) {
        if block.get("type").as_str() != Some("tool_result") {
            continue;
        }

        let text = match block.get("content") {
            Json::Str(text) => text.clone(),
            Json::Null => String::new(),
            other => pyjson::dumps(other, None, false),
        };

        let id = block.get("tool_use_id").as_str().unwrap_or("");
        let (name, command) = uses
            .iter()
            .find(|(i, _)| i == id)
            .map_or(("?".to_string(), String::new()), |u| u.1.clone());
        let length = text.chars().count();
        stats.tool_bytes.add(&name, length as f64);
        resident.add("tool results", length as f64);
        stats.results.push((length, name, command));

        if let Some(key) = refusal_key(&text) {
            stats.refusals.add(&key, 1.0);
            stats.refusal_bytes.add(&key, length as f64);
        }
    }
}

/// Summarise the rows of one transcript.
pub fn summarise(rows: &[Json], top: usize) -> Stats {
    let mut stats = Stats::default();
    let (mut seen, mut uses, mut resident) = (Vec::new(), Vec::new(), Counter::default());

    for row in rows {
        let kind = row.get("type").as_str().unwrap_or("");

        if kind == "attachment" {
            let attached = row
                .get("attachment")
                .get("type")
                .as_str()
                .unwrap_or("?")
                .to_string();
            let length = size_of(row.get("rendered")) as f64;
            stats.reminders.add(&attached, 1.0);
            stats.reminder_bytes.add(&attached, length);
            resident.add("reminders", length);
        }

        if kind == "assistant" {
            assistant(&mut stats, &mut seen, &mut resident, &mut uses, row);
        }

        if kind == "user" {
            user(&mut stats, &mut resident, &uses, row);
        }
    }

    stats.results.sort_by(|a, b| b.cmp(a));
    stats.results.truncate(top);

    stats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_and_sizes() {
        assert!((stamp("2026-06-10T15:43:01.500Z") - 1_781_106_181.5).abs() < 1e-6);
        assert!((stamp("2026-06-10T17:43:01+02:00") - 1_781_106_181.0).abs() < 1e-6);
        assert_eq!(size(&Json::Str("héllo".into())), 5);
        assert_eq!(size(&Json::parse("{\"a\": [1, 2]}").unwrap()), 13);
    }
}
