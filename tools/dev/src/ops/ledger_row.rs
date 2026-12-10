//! One ledger event (no transcript text: sizes, token counts, tool names, classes, short hashes)
//! and the content-free classification of tool calls.

use super::ledger_sha1;
use super::pyjson;
use crate::common::json::Json;
use crate::common::rx::re;

pub const COLUMNS: [&str; 14] = [
    "session",
    "ts",
    "kind",
    "model",
    "input",
    "cache_read",
    "cache_write",
    "write_1h",
    "output",
    "reasoning",
    "name",
    "cls",
    "key",
    "bytes",
];

/// kind: call | tool_use | tool_result | user | notification | reminder | hook | compact
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub session: String,
    pub ts: f64,
    pub kind: String,
    pub model: String,
    pub input: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub write_1h: i64,
    pub output: i64,
    pub reasoning: i64,
    pub name: String,
    pub cls: String,
    pub key: String,
    pub bytes: i64,
}

impl Row {
    pub fn new(session: &str, ts: f64, kind: &str) -> Row {
        Row {
            session: session.into(),
            ts,
            kind: kind.into(),
            ..Row::default()
        }
    }

    pub fn context(&self) -> i64 {
        self.input + self.cache_read + self.cache_write
    }

    /// Tab-separated row; the timestamp as ISO text (UTC) with milliseconds.
    pub fn tsv(&self) -> String {
        let cells = [
            self.session.clone(),
            iso(self.ts),
            self.kind.clone(),
            self.model.clone(),
            self.input.to_string(),
            self.cache_read.to_string(),
            self.cache_write.to_string(),
            self.write_1h.to_string(),
            self.output.to_string(),
            self.reasoning.to_string(),
            self.name.clone(),
            self.cls.clone(),
            self.key.clone(),
            self.bytes.to_string(),
        ];

        cells.join("\t")
    }
}

fn iso(stamp: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "microseconds of a timestamp fit"
    )]
    let micros = (stamp * 1e6).round() as i64;
    let (seconds, millis) = (
        micros.div_euclid(1_000_000),
        micros.rem_euclid(1_000_000) / 1000,
    );
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let phase = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * phase + 2) / 5 + 1;
    let month = if phase < 10 { phase + 3 } else { phase - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}+00:00",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Python truthiness of a JSON value.
pub fn truthy(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(flag) => *flag,
        Json::Num(number) => *number != 0.0,
        Json::Str(text) => !text.is_empty(),
        Json::Arr(items) => !items.is_empty(),
        Json::Obj(fields) => !fields.is_empty(),
    }
}

/// First truthy value (Python `a or b or c`); the last one when none is.
pub fn first<'a>(values: &[&'a Json]) -> &'a Json {
    values
        .iter()
        .find(|value| truthy(value))
        .or(values.last())
        .copied()
        .unwrap_or(&Json::Null)
}

/// Bytes of a string, or of the JSON text of anything else; 0 for a missing value.
pub fn size(value: &Json) -> i64 {
    let length = match value {
        Json::Null => 0,
        Json::Str(text) => text.len(),
        other => pyjson::dumps(other, None, false).len(),
    };

    i64::try_from(length).unwrap_or(i64::MAX)
}

pub fn size_text(text: &str) -> i64 {
    i64::try_from(text.len()).unwrap_or(i64::MAX)
}

/// Integer member (0 when absent).
pub fn number(object: &Json, key: &str) -> i64 {
    #[expect(clippy::cast_possible_truncation, reason = "token counts are integers")]
    let value = object.get(key).as_f64().unwrap_or(0.0) as i64;

    value
}

pub fn digest(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }

    ledger_sha1::hex(text.as_bytes())[..10].to_string()
}

pub fn is_doc_path(text: &str) -> bool {
    re(r"docs/|AGENTS\.md|CLAUDE\.md|\.agents/|README").is_match(text)
}

const READ_VERBS: &str = concat!(
    r"^(?:cat|sed|head|tail|grep|rg|find|ls|wc|tree|awk|cut|less|sort|",
    r"(?:python3 )?scripts/dev/(?:read|explore|outline|section|show)(?:\.py)?|",
    r"just (?:outline|review)|git (?:show|log|diff|ls-tree|blame|grep))\b"
);

/// Bucket a Bash command line by its segment heads: any non-read head means command output.
pub fn classify_command(command: &str) -> &'static str {
    let wrappers =
        re(r"^(?:\s*(?:cd \S+|timeout \d+|scripts/dev/dev|env(?: \w+=\S+)*|time|\w+=\S+)\s+)*");
    let heads: Vec<String> = re(r"[;&|()\n]+")
        .split(command)
        .map(|part| wrappers.replace(part, "").trim().to_string())
        .filter(|head| {
            !head.is_empty()
                && !head.starts_with("echo")
                && !head.starts_with('#')
                && !head.starts_with("mkdir")
        })
        .collect();

    if re(r"tail --pid|\.target/logs|\.log\b").is_match(command) {
        return "command output";
    }

    let reads = re(READ_VERBS);

    if !heads.is_empty() && heads.iter().all(|head| reads.is_match(head)) {
        return if is_doc_path(command) {
            "docs"
        } else {
            "file reads"
        };
    }

    "command output"
}

/// Content-free class and path/command hash of a tool call.
pub fn tool_class(name: &str, arguments: &Json) -> (String, String) {
    let text = |key: &str| arguments.get(key);

    if ["Bash", "shell", "exec_command", "local_shell"].contains(&name) {
        let command = first(&[text("command"), text("cmd")]);

        let line = match command {
            Json::Arr(parts) => {
                let words: Vec<String> = parts.iter().map(pyjson::text_of).collect();
                let wrapped = words.len() == 3 && ["-c", "-lc"].contains(&words[1].as_str());

                if wrapped {
                    words[2].clone()
                } else {
                    words.join(" ")
                }
            }
            Json::Null => String::new(),
            other => pyjson::text_of(other),
        };

        return (classify_command(&line).into(), digest(&line));
    }

    let path = match first(&[text("file_path"), text("path"), text("pattern")]) {
        Json::Null => String::new(),
        other => pyjson::text_of(other),
    };

    if !["Read", "Grep", "Glob"].contains(&name) {
        return (String::new(), digest(&path));
    }

    (
        if is_doc_path(&path) {
            "docs"
        } else {
            "file reads"
        }
        .into(),
        digest(&path),
    )
}

pub fn refused(body: &Json) -> bool {
    let head: String = match body {
        Json::Str(text) => text.chars().take(300).collect(),
        other => pyjson::dumps(other, None, false)
            .chars()
            .take(300)
            .collect(),
    };

    re(r"(?:PreToolUse|PostToolUse|Stop hook)[^\n]{0,40}(?:error|Blocked)").is_match(&head)
}
