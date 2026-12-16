//! `read`: numbered lines with a default limit on source reads (port of read.py).

use crate::common::{Result, finish};
use std::fmt::Write as _;
use std::process::ExitCode;

const HINT: &str = "Use just ctx outline or just ctx show, or run just read --all <file>.";
const USAGE: &str = "usage: read [--all] FILE [START [END]]";
const LIMIT: usize = 8000;

/// `FILE:START[-END]` split into its parts.
fn parse_spec(spec: &str) -> Option<(&str, usize, Option<usize>)> {
    let (path, tail) = spec.rsplit_once(':')?;

    let (first, last) = match tail.split_once('-') {
        Some((first, last)) => (first, Some(last)),
        None => (tail, None),
    };

    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());

    if path.is_empty() || !digits(first) || last.is_some_and(|l| !digits(l)) {
        return None;
    }

    Some((path, first.parse().ok()?, last.and_then(|l| l.parse().ok())))
}

fn read_text(path: &str) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let text = String::from_utf8_lossy(&bytes).into_owned();

    Ok(if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    })
}

fn multi(specs: &[String]) -> Result<()> {
    let mut used = 0;

    for spec in specs {
        let (path, first, last) = parse_spec(spec).ok_or("bad spec")?;
        let last = last.unwrap_or(first + 79);

        if last < first || last - first + 1 > 200 {
            return Err(format!(
                "{spec}: ranges are ascending and at most 200 lines. {HINT}"
            ));
        }

        let text = read_text(path)?;
        let lines: Vec<&str> = text
            .split_inclusive('\n')
            .skip(first.saturating_sub(1))
            .take(last + 1 - first)
            .collect();
        let mut out = format!("== {path}:{first}-{}\n", first + lines.len() - 1);

        for (offset, line) in lines.iter().enumerate() {
            let line = line.strip_suffix('\n').unwrap_or(line);
            let clipped: String = line.chars().take(240).collect();
            let _ = writeln!(out, "{:6}\t{clipped}", first + offset);
        }

        if used + out.chars().count() > LIMIT {
            return Err(format!(
                "8 KiB reached before {spec}: split the call or narrow the ranges."
            ));
        }

        print!("{out}");
        used += out.chars().count();
    }

    Ok(())
}

fn single(args: &[String]) -> Result<()> {
    let all = args.iter().any(|arg| arg == "--all");
    let rest: Vec<&String> = args.iter().filter(|arg| *arg != "--all").collect();

    if rest.is_empty() || rest.len() > 3 {
        return Err(USAGE.to_string());
    }

    let file = rest[0];
    let number = |text: &String| text.parse::<usize>().map_err(|_| USAGE.to_string());
    let start_arg = rest.get(1).map(|t| number(t)).transpose()?;
    let end_arg = rest.get(2).map(|t| number(t)).transpose()?;
    let is_digits = std::path::Path::new(file)
        .file_name()
        .is_some_and(|n| n.to_string_lossy().bytes().all(|b| b.is_ascii_digit()));

    if is_digits && !std::path::Path::new(file).exists() {
        return Err(format!(
            "{USAGE}; got a line number where FILE belongs: put FILE first."
        ));
    }

    let start = start_arg.unwrap_or(1);

    if start < 1 || end_arg.is_some_and(|end| end < start) {
        return Err("Line numbers must be positive and in ascending order.".into());
    }

    if all && start_arg.is_some() {
        return Err("--all takes a file without line numbers.".into());
    }

    if end_arg.is_some_and(|end| end - start + 1 > 200) {
        return Err(format!("Range exceeds 200 lines. {HINT}"));
    }

    let text = read_text(file)?;
    let wanted = end_arg.map_or(usize::MAX, |end| end + 1 - start);
    let lines: Vec<&str> = text
        .split_inclusive('\n')
        .skip(start - 1)
        .take(wanted)
        .collect();

    if !all {
        let limit = if start_arg.is_none() { 150 } else { 200 };

        if lines.len() > limit {
            return Err(format!("Read exceeds {limit} lines. {HINT}"));
        }
    }

    let mut out = String::new();

    for (offset, line) in lines.iter().enumerate() {
        let _ = write!(out, "{:6}\t{line}", start + offset);

        if !line.ends_with('\n') {
            out.push('\n');
        }
    }

    print!("{out}");

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    let specs = !args.is_empty() && args.iter().all(|arg| parse_spec(arg).is_some());

    finish(if specs { multi(args) } else { single(args) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_forms() {
        assert_eq!(parse_spec("a/b.rs:3-9"), Some(("a/b.rs", 3, Some(9))));
        assert_eq!(parse_spec("a:b.rs:7"), Some(("a:b.rs", 7, None)));
        assert_eq!(parse_spec("a.rs"), None);
        assert_eq!(parse_spec("a.rs:3-"), None);
    }

    #[test]
    fn multi_is_bounded_to_eight_kib() {
        let path = format!("{}/src/ops/read.rs:1-200", env!("CARGO_MANIFEST_DIR"));
        let error = multi(&vec![path; 40]).unwrap_err();

        assert!(error.contains("8 KiB"), "{error}");
    }
}
