//! `slowest [--base REF] [--min SECS]`: the changed crates' tests, twice at once; slow ones.

use std::collections::BTreeMap;
use std::process::Command;

use crate::{Outcome, changed, code_byte, root, say, sayln, spawn, timing};

/// Log lines shown when a run fails.
const TAIL: usize = 30;

#[derive(Debug, PartialEq)]
struct Options {
    base: Option<String>,
    min: f64,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        base: None,
        min: 0.8,
    };
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let value = words
            .next()
            .ok_or_else(|| format!("`{word}` needs a value"))?;
        match word.as_str() {
            "--base" => options.base = Some(value.clone()),
            "--min" => {
                options.min = value
                    .parse()
                    .map_err(|_| format!("`{value}` is not a number of seconds"))?;
            }
            _ => return Err(format!("unknown argument `{word}`")),
        }
    }
    Ok(options)
}

/// `cargo nextest run -p a -p b EXTRA...` in the workspace root.
fn nextest(workspace: &std::path::Path, crates: &[String], extra: &[&str]) -> Command {
    let mut command = Command::new("cargo");
    command.current_dir(workspace).args(["nextest", "run"]);
    for name in crates {
        command.args(["-p", name]);
    }
    command.args(extra).envs(timing::NEXTEST_ENV);
    command
}

pub fn main(args: &[String], out: &mut String) -> Outcome {
    let options = options(args)?;
    let root = root()?;
    let base = options
        .base
        .as_deref()
        .unwrap_or_else(|| changed::default_base(&root));
    let crates: Vec<String> = changed::crates(&root, base)?.into_iter().collect();
    if crates.is_empty() {
        sayln!(out, "slowest: no crate changed since {base}");
        return Ok(0);
    }
    let build = spawn::log_path(&root, "slowest-build")?;
    let (code, text) = spawn::logged(&mut nextest(&root, &crates, &["--no-run"]), &build)?;
    if code != 0 {
        say!(out, "slowest: build failed\n{}", spawn::tail(&text, TAIL));
        return Ok(code_byte(code));
    }
    let logs = [
        spawn::log_path(&root, "slowest-1")?,
        spawn::log_path(&root, "slowest-2")?,
    ];
    let first = spawn::start(&mut nextest(&root, &crates, &[]), &logs[0])?;
    let second = spawn::start(&mut nextest(&root, &crates, &[]), &logs[1])?;
    let runs = [
        spawn::finish(first, &logs[0])?,
        spawn::finish(second, &logs[1])?,
    ];
    let mut times = BTreeMap::new();
    for (_, text) in &runs {
        timing::record(&mut times, text);
    }
    let slow: Vec<_> = timing::ranked(&times)
        .into_iter()
        .filter(|(_, seconds)| *seconds >= options.min)
        .collect();
    sayln!(
        out,
        "slowest: {} tests of {} ran twice at once; {} at or over {} s",
        times.len(),
        crates.join(", "),
        slow.len(),
        options.min
    );
    say!(out, "{}", timing::show(&slow));
    if let Some(((code, text), log)) = runs.iter().zip(&logs).find(|((code, _), _)| *code != 0) {
        say!(
            out,
            "slowest: a run exited {code}; log {}\n{}",
            log.display(),
            spawn::tail(text, TAIL)
        );
        return Ok(code_byte(*code));
    }
    Ok(u8::from(!slow.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn defaults_and_flags() {
        assert_eq!(
            options(&[]),
            Ok(Options {
                base: None,
                min: 0.8
            })
        );
        assert_eq!(
            options(&words("--min 0.5 --base dev")),
            Ok(Options {
                base: Some("dev".into()),
                min: 0.5
            })
        );
    }

    #[test]
    fn bad_flags_are_errors() {
        assert!(options(&words("--min")).is_err());
        assert!(options(&words("--min fast")).is_err());
        assert!(options(&words("--fast 1")).is_err());
    }

    #[test]
    fn nextest_names_each_crate() {
        let command = nextest(
            std::path::Path::new("e"),
            &["a".into(), "b".into()],
            &["--no-run"],
        );
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["nextest", "run", "-p", "a", "-p", "b", "--no-run"]);
    }
}
