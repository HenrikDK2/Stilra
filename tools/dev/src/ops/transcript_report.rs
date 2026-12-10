//! `transcript-stats` CLI: single-session report and the per-session table.

use super::args::Args;
use super::transcript_stats::{Counter, Stats, summarise};
use super::transcript_table::{median, table};
use crate::common::json::Json;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Python `repr(str)`.
fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(quote);

    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c => out.push(c),
        }
    }

    out.push(quote);

    out
}

pub fn report(stats: &Stats) -> String {
    let mut out = String::new();
    let calls = &stats.calls;

    if calls.is_empty() {
        return "no assistant calls\n".into();
    }

    let contexts: Vec<f64> = calls.iter().map(|c| c.context).collect();
    let gaps: Vec<f64> = calls.windows(2).map(|w| w[1].time - w[0].time).collect();
    let (usage, chars) = (&stats.usage, &stats.out);
    let mean = contexts.iter().sum::<f64>() / contexts.len() as f64;
    let max = contexts.iter().copied().fold(f64::MIN, f64::max);
    let _ = writeln!(
        out,
        "calls {}, span {:.0} min",
        calls.len(),
        (calls[calls.len() - 1].time - calls[0].time) / 60.0
    );
    let _ = writeln!(
        out,
        "context mean {:.0}K max {:.0}K first {:.0}K",
        mean / 1e3,
        max / 1e3,
        contexts[0] / 1e3
    );
    let mut buckets: Vec<(i64, usize)> = Vec::new();

    for context in &contexts {
        let key = (context / 50_000.0).floor() as i64 * 50;

        match buckets.iter_mut().find(|b| b.0 == key) {
            Some(slot) => slot.1 += 1,
            None => buckets.push((key, 1)),
        }
    }

    buckets.sort_unstable();
    let histogram: Vec<String> = buckets.iter().map(|(k, v)| format!("{k}+:{v}")).collect();
    let _ = writeln!(out, "context histogram (K): {}", histogram.join(", "));
    let _ = writeln!(
        out,
        "cache_read {:.2}M cache_write {:.2}M output {:.0}K (thinking {:.0}K)",
        usage.get("cache_read_input_tokens") / 1e6,
        usage.get("cache_creation_input_tokens") / 1e6,
        usage.get("output_tokens") / 1e3,
        usage.get("thinking_tokens") / 1e3
    );
    let inputs: f64 = chars
        .0
        .iter()
        .filter(|(k, _)| k.starts_with("input_chars"))
        .map(|s| s.1)
        .sum();
    let _ = writeln!(
        out,
        "output chars: thinking {}, text {}, tool inputs {}",
        chars.get("thinking_chars"),
        chars.get("text_chars"),
        inputs
    );

    if !gaps.is_empty() {
        let max_gap = gaps.iter().copied().fold(f64::MIN, f64::max);
        let over = |limit: f64| gaps.iter().filter(|g| **g > limit).count();
        let _ = writeln!(
            out,
            "gap s: median {:.0}, max {:.0}, >300s {}, >3600s {}",
            median(&gaps),
            max_gap,
            over(300.0),
            over(3600.0)
        );
    }

    out.push_str("tool calls / result bytes:\n");

    for (name, count) in stats.tools.most_common() {
        let _ = writeln!(
            out,
            "  {name}: {count} calls, {} B results, {} B input",
            stats.tool_bytes.get(&name),
            chars.get(&format!("input_chars:{name}"))
        );
    }

    out.push_str("largest results:\n");

    for (length, name, command) in &stats.results {
        let _ = writeln!(out, "  {length} B {name} {command}");
    }

    for (text, count) in stats.refusals.most_common().into_iter().take(8) {
        let _ = writeln!(
            out,
            "refusal x{count} ({} B): {}",
            stats.refusal_bytes.get(&text),
            repr(&text)
        );
    }

    out.push_str(&shares(stats));

    out
}

fn shares(stats: &Stats) -> String {
    let mut out =
        String::from("cache-read share by class (resident bytes scaled to measured context):\n");
    let mut totals = Counter::default();
    let fixed = stats.snapshots[0].0;

    for (context, resident) in &stats.snapshots {
        let scale = (context - fixed).max(0.0)
            / if resident.total() == 0.0 {
                1.0
            } else {
                resident.total()
            };
        totals.add("fixed prefix", fixed);

        for (name, count) in &resident.0 {
            totals.add(name, count * scale);
        }
    }

    let whole = if totals.total() == 0.0 {
        1.0
    } else {
        totals.total()
    };

    for (name, tokens) in totals.most_common() {
        let _ = writeln!(
            out,
            "  {name}: {:.2}M ({:.0}%)",
            tokens / 1e6,
            tokens / whole * 100.0
        );
    }

    let reminders: Vec<String> = stats
        .reminders
        .most_common()
        .into_iter()
        .take(8)
        .map(|(k, v)| format!("{k} {v}/{}", stats.reminder_bytes.get(&k)))
        .collect();
    let _ = writeln!(
        out,
        "attachments/reminders (count, bytes): {}",
        reminders.join(", ")
    );

    out
}

fn load(path: &Path) -> Result<Vec<Json>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;

    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| Json::parse(l).map_err(|e| format!("{}: {e}", path.display())))
        .collect()
}

fn files_of(arguments: &[String]) -> Vec<PathBuf> {
    let mut found = Vec::new();

    for argument in arguments {
        let path = PathBuf::from(argument);

        if path.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(&path)
                .map(|d| {
                    d.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
                        .collect()
                })
                .unwrap_or_default();
            inside.sort();
            found.extend(inside);
        } else {
            found.push(path);
        }
    }

    found
}

fn go(args: &[String]) -> Result<String, String> {
    let parsed = Args::parse(args, &["--top", "--price"], &[])?;

    if parsed.positional.is_empty() {
        return Err("the following arguments are required: paths".into());
    }

    let top = parsed.number("--top", 10)?;
    let mut prices: Vec<(String, Vec<f64>)> = vec![("sonnet".into(), vec![2.5, 10.0, 0.10, 4.0])];

    for item in parsed.values("--price") {
        let (label, values) = item.split_once('=').unwrap_or((item, ""));
        let numbers = values
            .split(',')
            .map(|v| {
                v.trim()
                    .parse::<f64>()
                    .map_err(|e| format!("--price {item}: {e}"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        prices.push((label.to_string(), numbers));
    }

    let files = files_of(&parsed.positional);

    if files.len() == 1 && !Path::new(&parsed.positional[0]).is_dir() {
        return Ok(report(&summarise(&load(&files[0])?, top)));
    }

    let mut sessions = Vec::new();

    for file in &files {
        let stem = file
            .file_stem()
            .map_or(String::new(), |s| s.to_string_lossy().into_owned());
        sessions.push((stem, summarise(&load(file)?, top)));
    }

    Ok(table(&sessions, &prices))
}

pub fn run(args: &[String]) -> ExitCode {
    match go(args) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("transcript-stats: error: {message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_matches_python() {
        assert_eq!(repr("Blocked: it's"), "\"Blocked: it's\"");
        assert_eq!(repr("a\nb'\""), "'a\\nb\\'\"'");
    }
}
