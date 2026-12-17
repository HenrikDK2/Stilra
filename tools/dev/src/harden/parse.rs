//! Parsers of harden findings: sanitizer and panic logs, fuzz crash directories, cargo-deny JSON,
//! nextest JUnit or CI logs and audit files.

use crate::common::rx::re;
use crate::common::sha256::sha256;
use std::path::Path;

pub const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];
const MEMORY_KINDS: [&str; 5] = [
    "overflow",
    "use-after",
    "double-free",
    "invalid-free",
    "UndefinedBehavior",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub id: String,
    pub class: String,
    pub severity: String,
    pub source: String,
    pub file: String,
    pub evidence: String,
    pub cause: String,
}

fn digest(parts: &[&str]) -> String {
    sha256(parts.join("\u{1f}").as_bytes())[..8].to_owned()
}

pub fn finding(
    prefix: &str,
    key: &[&str],
    (class, severity): (&str, &str),
    source: &str,
    file: &str,
    cause: String,
) -> Finding {
    Finding {
        id: format!("{prefix}-{}", digest(key)),
        class: class.into(),
        severity: severity.into(),
        source: source.into(),
        file: file.into(),
        evidence: "cloud".into(),
        cause,
    }
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// (label, file) of one stack-frame or panic-location line.
fn frame_of(line: &str) -> Option<(String, String)> {
    if let Some(c) = re(r"^\s*#\d+\s+0x[0-9a-f]+\s+in\s+(\S+)\s*(\S*)").captures(line) {
        let file = base(c[2].split(':').next().unwrap_or("")).to_owned();
        return Some((format!("{} {file}", &c[1]).trim().to_owned(), file));
    }
    let c = re(r"^\s*(?:-->|at)\s+(\S+?):(\d+)")
        .captures(line)
        .or_else(|| re(r"panicked at (\S+?):(\d+)").captures(line))?;
    let file = base(&c[1]).to_owned();
    Some((format!("{file}:{}", &c[2]), file))
}

fn top_frames(lines: &[&str]) -> Vec<(String, String)> {
    let mut frames: Vec<(String, String)> = Vec::new();
    for frame in lines.iter().filter_map(|line| frame_of(line)) {
        if !frames.contains(&frame) {
            frames.push(frame);
        }
        if frames.len() == 3 {
            break;
        }
    }
    frames
}

/// The label of a block-starting line: sanitizer kind, Miri UB or panic.
fn block_label(line: &str) -> Option<String> {
    if let Some(c) = re(r"ERROR: (\w+Sanitizer|libFuzzer)[: ]+([\w-]+)").captures(line) {
        return Some(c[2].to_owned());
    }
    if re(r"error: Undefined Behavior: ").is_match(line) {
        return Some("UndefinedBehavior".into());
    }
    re(r"panicked at (\S+?):(\d+)")
        .is_match(line)
        .then(|| "panic".into())
}

/// One finding per error block of a sanitizer, Miri or panic log, deduplicated by top frames.
pub fn sanitizer_log(path: &str, text: &str, source: Option<&str>) -> Vec<Finding> {
    let lines: Vec<&str> = text.lines().collect();
    let starts: Vec<usize> = (0..lines.len())
        .filter(|&i| block_label(lines[i]).is_some())
        .collect();
    let mut found = Vec::new();
    for (n, &at) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(lines.len());
        let label = block_label(lines[at]).unwrap_or_default();
        let frames = top_frames(&lines[at..end]);
        let names: Vec<&str> = frames.iter().map(|(name, _)| name.as_str()).collect();
        let sec = MEMORY_KINDS.iter().any(|kind| label.contains(kind));
        let mut key = vec![label.as_str()];
        key.extend(&names);
        if names.is_empty() {
            key.push(path);
        }
        let source = source.map_or_else(|| format!("sanitizer:{}", base(path)), str::to_owned);
        let file = frames.first().map_or(path, |(_, file)| file.as_str());
        let trace = if names.is_empty() {
            "unknown frame".to_owned()
        } else {
            names.join(" <- ")
        };
        found.push(finding(
            "S",
            &key,
            if sec {
                ("sec", "high")
            } else {
                ("bug", "medium")
            },
            &source,
            file,
            format!("{label} at {trace}"),
        ));
    }
    found
}

/// Fuzz crash directory `.../fuzz/NAME/crashes`: one finding per crash file.
pub fn crash_dir(path: &Path) -> Result<Vec<Finding>, String> {
    let name_of = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let target = if name_of(path) == "crashes" {
        name_of(path.parent().unwrap_or(path))
    } else {
        name_of(path)
    };
    let mut files: Vec<_> = std::fs::read_dir(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| p.is_file() && p.extension().is_none_or(|ext| ext != "log"))
        .collect();
    files.sort();
    let mut found = Vec::new();
    for file in files {
        let name = name_of(&file);
        let kind = name.split('-').next().unwrap_or("");
        let source = format!("fuzz:{target}");
        let log = std::fs::read_to_string(file.with_file_name(format!("{name}.log"))).ok();
        let from_log = log
            .map(|text| sanitizer_log(&name, &text, Some(&source)))
            .unwrap_or_default();
        if !from_log.is_empty() {
            found.extend(from_log);
            continue;
        }
        let bytes = std::fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        let sec = matches!(kind, "crash" | "leak");
        let hash = sha256(&bytes);
        found.push(finding(
            "F",
            &[&target, &hash],
            if sec {
                ("sec", "high")
            } else {
                ("bug", "medium")
            },
            &source,
            &name,
            format!("{kind} input {name}"),
        ));
    }
    Ok(found)
}
