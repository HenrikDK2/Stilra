//! `wait-for PATH [PATTERN] [TIMEOUT_SECONDS=600]`: block until a file exists (and, with
//! PATTERN, has a line matching that regex), for run_in_background commands instead of sleep
//! loops. Exit 0 when satisfied, 124 on timeout.

use regex_lite::Regex;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

fn satisfied(path: &Path, pattern: Option<&Regex>, wanted: bool) -> bool {
    if !path.exists() {
        return false;
    }

    match pattern {
        None if !wanted => true,
        None => false,
        Some(regex) => std::fs::read(path)
            .map(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .lines()
                    .any(|line| regex.is_match(line))
            })
            .unwrap_or(false),
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let Some(path) = args.first() else {
        eprintln!("wait-for: usage: wait-for PATH [PATTERN] [TIMEOUT_SECONDS]");
        return ExitCode::FAILURE;
    };
    let text = args.get(1).map_or("", String::as_str);
    let limit = args.get(2).map_or(600.0, |text| {
        text.parse()
            .ok()
            .filter(|s: &f64| s.is_finite())
            .unwrap_or(0.0)
    });
    // An empty pattern matches any file; an invalid one never matches, like a failing grep.
    let wanted = !text.is_empty();
    let regex = wanted.then(|| Regex::new(text).ok()).flatten();
    let broken = wanted && regex.is_none();
    let path = Path::new(path);
    let start = Instant::now();

    loop {
        let elapsed = start.elapsed();

        if !broken && satisfied(path, regex.as_ref(), wanted) {
            println!(
                "wait-for: {} ready after {}s",
                path.display(),
                elapsed.as_secs()
            );
            return ExitCode::SUCCESS;
        }

        if elapsed.as_secs_f64() >= limit {
            let suffix = if wanted {
                format!(" to match {text}")
            } else {
                String::new()
            };
            eprintln!(
                "wait-for: timed out after {limit}s waiting for {}{suffix}",
                path.display()
            );
            return ExitCode::from(124);
        }

        let left = Duration::from_secs_f64((limit - elapsed.as_secs_f64()).min(0.2));
        std::thread::sleep(left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_file_without_pattern_is_ready() {
        assert!(satisfied(Path::new("Cargo.toml"), None, false));
        assert!(!satisfied(Path::new("no/such/file"), None, false));
    }

    #[test]
    fn pattern_must_match_a_line() {
        let regex = Regex::new("^\\[package\\]$").unwrap();
        assert!(satisfied(Path::new("Cargo.toml"), Some(&regex), true));
        assert!(!satisfied(
            Path::new("Cargo.toml"),
            Some(&Regex::new("zzz-none").unwrap()),
            true
        ));
    }
}
