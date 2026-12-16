//! Use the existing session diagnostics to identify the recording's builds (metadata.py).

use crate::json::{self, Dict, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// `STILRA_LOG_DIR`, else `$XDG_STATE_HOME/stilra/logs` (`~/.local/state` by default).
fn log_directory() -> PathBuf {
    let variable = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };

    variable("STILRA_LOG_DIR").unwrap_or_else(|| {
        variable("XDG_STATE_HOME")
            .unwrap_or_else(|| crate::host::home().join(".local/state"))
            .join("stilra/logs")
    })
}

/// `re.fullmatch(r".+\.log(?:\.[12])?", name)`.
fn log_name(name: &str) -> bool {
    let base = name.strip_suffix(".1").or_else(|| name.strip_suffix(".2"));
    let candidates = [Some(name), base];

    candidates
        .into_iter()
        .flatten()
        .any(|stem| stem.len() > 4 && stem.ends_with(".log"))
}

/// `build_metadata(pids)`: component builds and the wm's version, renderer and config.
pub fn build_metadata(pids: &BTreeSet<String>) -> Value {
    build_metadata_in(&log_directory(), pids)
}

pub fn build_metadata_in(directory: &Path, pids: &BTreeSet<String>) -> Value {
    let mut names: Vec<String> = crate::host::names(directory)
        .into_iter()
        .filter(|name| name.contains(".log"))
        .collect();
    names.sort_unstable_by(|left, right| right.cmp(left));
    let mut builds = Dict::new();
    let mut wm = Dict::new();

    for name in names.iter().filter(|name| log_name(name)) {
        if let Ok(bytes) = std::fs::read(directory.join(name)) {
            inspect(&String::from_utf8_lossy(&bytes), pids, &mut builds, &mut wm);
        }
    }

    let mut result = Dict::new();
    result.insert("builds", Value::List(builds.values().cloned().collect()));
    result.extend(wm.iter().map(|(key, value)| (key.clone(), value.clone())));

    Value::Dict(result)
}

fn inspect(text: &str, pids: &BTreeSet<String>, builds: &mut Dict, wm: &mut Dict) {
    for row in text.split_inclusive('\n') {
        let (prefix, message) = row.split_once(" msg=").unwrap_or((row, ""));
        let header: Vec<&str> = prefix.split_whitespace().take(6).collect();

        if header.len() < 6 || !header[2].starts_with("pid=") {
            continue;
        }

        let pid = &header[2][4..];
        let component = header[4].strip_prefix("component=").unwrap_or(header[4]);
        let category = header[5].strip_prefix("category=").unwrap_or(header[5]);
        let relevant = category == "startup"
            || (component == "wm" && (category == "config" || category == "renderer"));

        if !pids.contains(pid) || !relevant {
            continue;
        }

        let fields = parse_fields(prefix);
        let message = message.trim();

        if category == "startup" && message == "starting" {
            let mut build = Dict::new();
            build.insert("pid", pid.parse::<i64>().unwrap_or_default());
            build.insert("component", component);
            build.insert(
                "version",
                fields.get("version").cloned().unwrap_or_default(),
            );
            build.insert("git_rev", fields.get("commit").cloned().unwrap_or_default());

            if component == "wm" {
                wm.insert("version", build.get("version").cloned().unwrap_or_default());
                wm.insert("git_rev", build.get("git_rev").cloned().unwrap_or_default());
            }

            builds.insert(pid, build);
        } else if category == "renderer" && fields.contains_key("renderer") {
            wm.insert(
                "renderer",
                fields.get("renderer").cloned().unwrap_or_default(),
            );
            wm.insert("gpu", fields.get("device").cloned().unwrap_or_default());
        } else if category == "config" && message == "compositor configuration source" {
            let Some(config) = fields
                .get("path")
                .filter(|config| config.truthy() && config.as_str() != Some("None"))
            else {
                continue;
            };
            let config = config.clone();
            wm.insert("config", config.clone());

            if let Ok(bytes) = std::fs::read(crate::py::str_of(&config)) {
                wm.insert("config_sha256", stilra_os::sha256::hex(&bytes));
            }
        }
    }
}

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

/// The end of a `"(?:\\.|[^"\\])*"` string starting at `start`, past its closing quote.
fn quoted(text: &[u8], start: usize) -> Option<usize> {
    if text.get(start) != Some(&b'"') {
        return None;
    }

    let mut at = start + 1;

    loop {
        match *text.get(at)? {
            b'"' => return Some(at + 1),
            b'\\' if text.get(at + 1).is_some_and(|next| *next != b'\n') => at += 2,
            b'\\' => return None,
            _ => at += 1,
        }
    }
}

/// `FIELD.findall(prefix)`: `key=Some("…")`, `key="…"` and `key=word` fields; JSON strings
/// decoded, undecodable ones skipped, later keys winning.
fn parse_fields(prefix: &str) -> Dict {
    let text = prefix.as_bytes();
    let mut fields = Dict::new();
    let mut at = 0;

    while at < text.len() {
        let key_end = at + text[at..].iter().take_while(|byte| word(**byte)).count();

        if key_end == at || text.get(key_end) != Some(&b'=') {
            // Every later start inside the same word run fails the same way.
            at = key_end.max(at + 1);
            continue;
        }

        let value = key_end + 1;
        let key = &prefix[at..key_end];
        let wrapped = text[value..]
            .starts_with(b"Some(")
            .then(|| quoted(text, value + 5))
            .flatten()
            .filter(|end| text.get(*end) == Some(&b')'));

        if let Some(end) = wrapped {
            decode_into(&mut fields, key, &text[value + 5..end]);
            at = end + 1;
        } else if let Some(end) = quoted(text, value) {
            decode_into(&mut fields, key, &text[value..end]);
            at = end;
        } else {
            let end = value
                + prefix[value..]
                    .find(char::is_whitespace)
                    .unwrap_or(prefix.len() - value);

            if end == value {
                at = key_end;
                continue;
            }

            fields.insert(key, &prefix[value..end]);
            at = end;
        }
    }

    fields
}

fn decode_into(fields: &mut Dict, key: &str, literal: &[u8]) {
    if let Ok(value) = json::parse(literal) {
        fields.insert(key, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_follow_the_python_regex() {
        let fields = parse_fields(concat!(
            r#"t=1 pid=7 level=info component=wm category=startup "#,
            r#"version=Some("0.1 \"x\"") commit="abc" a=Some(b) n= x"#,
        ));
        assert_eq!(fields.get("version"), Some(&Value::from("0.1 \"x\"")));
        assert_eq!(fields.get("commit"), Some(&Value::from("abc")));
        assert_eq!(fields.get("a"), Some(&Value::from("Some(b)")));
        assert_eq!(fields.get("pid"), Some(&Value::from("7")));
        assert!(!fields.contains_key("n"));
        assert!(
            log_name("wm.log")
                && log_name("wm.log.2")
                && !log_name("wm.log.3")
                && !log_name(".log")
        );
    }

    #[test]
    fn builds_from_logs() {
        let directory =
            std::env::temp_dir().join(format!("stilra-profile-metadata-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("wm.log"),
            "2026 x pid=10 info component=wm category=startup version=\"1.2\" \
             commit=\"deadbeef\" msg=starting\n\
             2026 x pid=10 info component=wm category=renderer renderer=vulkan \
             device=\"AMD\" msg=ready\n\
             2026 x pid=11 info component=panel category=startup version=\"1.2\" msg=starting\n",
        )
        .unwrap();
        let pids = BTreeSet::from(["10".to_owned()]);
        let found = build_metadata_in(&directory, &pids);
        assert_eq!(
            json::dumps(&found, json::Style::Spaced),
            concat!(
                r#"{"builds": [{"pid": 10, "component": "wm", "version": "1.2", "#,
                r#""git_rev": "deadbeef"}], "version": "1.2", "git_rev": "deadbeef", "#,
                r#""renderer": "vulkan", "gpu": "AMD"}"#
            )
        );
        let _ = std::fs::remove_dir_all(&directory);
    }
}
