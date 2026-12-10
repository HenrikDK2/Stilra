//! File-read half of the token guard: estimate what `cat`/`head`/`tail` would print.

use super::token_common::{OUTPUT_BYTES, sink_after};
use crate::common::regex::Regex;
use crate::common::shlex;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Files longer than this are read in parts (`just outline`, `just show`, `sed -n`).
pub const LONG_FILE_LINES: usize = 150;

/// One direct file read: the file, how it is read (`cat`, `head`, `tail`, `long head`), bytes.
pub struct Target {
    pub path: PathBuf,
    pub mode: String,
    pub size: usize,
}

pub fn exceeds_line_limit(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };

    let mut reader = BufReader::new(file);
    let mut count = 0;
    let mut line = Vec::new();

    while count <= LONG_FILE_LINES && reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        count += 1;
        line.clear();
    }

    count > LONG_FILE_LINES
}

/// Inspect only the first or last budget-sized chunk.
fn line_read_size(path: &Path, size: u64, limit: usize, tool: &str) -> Option<usize> {
    let mut file = File::open(path).ok()?;

    if tool == "tail" {
        file.seek(SeekFrom::Start(
            size.saturating_sub(OUTPUT_BYTES as u64 + 1),
        ))
        .ok()?;
    }

    let mut data = Vec::new();
    file.take(OUTPUT_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;

    if limit == 0 {
        return Some(0);
    }

    let lines: Vec<&[u8]> = data.split_inclusive(|b| *b == b'\n').collect();

    let selected = if tool == "head" {
        &lines[..limit.min(lines.len())]
    } else {
        &lines[lines.len().saturating_sub(limit)..]
    };

    Some(selected.iter().map(|l| l.len()).sum())
}

/// `-n N`, `-c N`, `-N`, `-nN`, `-cN` of head/tail: (line limit, byte limit).
fn limits(words: &[String]) -> (usize, Option<usize>) {
    let (mut lines, mut bytes) = (10, None);
    let compact = Regex::new(r"-[nc]?\d+", "");

    for (index, word) in words.iter().enumerate() {
        let next = words.get(index + 1).and_then(|n| {
            n.chars()
                .all(|c| c.is_ascii_digit())
                .then(|| n.parse().ok())
                .flatten()
        });

        match (word.as_str(), next) {
            ("-n", Some(n)) => lines = n,
            ("-c", Some(n)) => bytes = Some(n),
            _ if compact.full_match(word) => {
                let digits = word.trim_start_matches(['-', 'n', 'c']);
                let value = digits.parse().unwrap_or(0);

                if word.starts_with("-c") {
                    bytes = Some(value);
                } else {
                    lines = value;
                }
            }
            _ => {}
        }
    }

    (lines, bytes)
}

fn expand(word: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();

    match word.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            PathBuf::from(format!("{home}{rest}"))
        }
        _ => PathBuf::from(word),
    }
}

fn target(tool: &str, words: &[String], cwd: &Path) -> Vec<Target> {
    let (line_limit, byte_limit) = if tool == "cat" {
        (10, None)
    } else {
        limits(words)
    };
    let mut targets = Vec::new();

    for word in words {
        if word.starts_with('-') || word.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }

        let path = cwd.join(expand(word));
        let Ok(meta) = std::fs::metadata(&path).and_then(|m| {
            if m.is_file() {
                Ok(m)
            } else {
                Err(std::io::ErrorKind::NotFound.into())
            }
        }) else {
            continue;
        };
        let mut size = meta.len() as usize;

        if tool != "cat" {
            if let Some(limit) = byte_limit {
                size = size.min(limit);
            } else if size > OUTPUT_BYTES {
                size = line_read_size(&path, meta.len(), line_limit, tool).unwrap_or(size);
            }
        }

        let long = tool == "head" && byte_limit.is_none() && line_limit > LONG_FILE_LINES;
        let mode = if long { "long head" } else { tool }.to_string();
        targets.push(Target { path, mode, size });
    }

    targets
}

/// Each direct file read, read mode, and estimated bytes.
pub fn read_targets(command: &str, cwd: &Path) -> Vec<Target> {
    let segment = Regex::new(
        r"(?:^|[;&|\n]|\bthen\b|\bdo\b)\s*(cat|head|tail)\s+([^;&|\n]*)",
        "",
    );
    let mut targets = Vec::new();

    for found in segment.find_all(command) {
        let (Some(tool), Some(rest)) = (found.group(command, 1), found.group(command, 2)) else {
            continue;
        };

        if rest.contains('>') || sink_after(command, found.end()) {
            continue;
        }

        if let Some(words) = shlex::split(rest, false) {
            targets.extend(target(tool, &words, cwd));
        }
    }

    targets
}
