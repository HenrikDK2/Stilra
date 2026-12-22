//! `slowest [--base REF] [--min SECS]`: the changed crates' tests, twice at once; slow ones.
//! Both runs share one sandbox, so they also meet each other's files, sockets and locks.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use crate::{Outcome, cargo, changed, code_byte, root, say, sayln, spawn, timing};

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

/// Builds the tests and the `journey-wm` that app journeys drive, as `test-crates` does.
const BUILD: &str = r#"cargo flow-build --quiet --locked -p wm-journey --bin journey-wm &&
exec "$@""#;
/// Runs the command twice at once, each into its log; prints both exit codes. A shell starts
/// background jobs with interrupts ignored, which the tests would inherit: `env` undoes that.
const TWICE: &str = r#"one=$1 two=$2; shift 2
env --default-signal=INT,QUIT "$@" >"$one" 2>&1 & first=$!
"$@" >"$two" 2>&1; second=$?
wait "$first"; echo "$? $second""#;

/// `sh -c SCRIPT sh LOGS... cargo nextest run ...` in the sandbox of `test-crates`.
fn sandboxed(workspace: &Path, script: &str, logs: &[&str], nextest: &[String]) -> Command {
    let mut command = Command::new(workspace.join("tools/scripts/dev/sandbox"));
    command.current_dir(workspace).arg("env");
    command.args(timing::NEXTEST_ENV.map(|(name, value)| format!("{name}={value}")));
    command.args(["sh", "-c", script, "sh"]).args(logs);
    command.args(nextest);
    command
}

/// The two exit codes `TWICE` printed.
fn codes(text: &str) -> Option<[i32; 2]> {
    let (first, second) = text.lines().last()?.split_once(' ')?;
    Some([first.parse().ok()?, second.parse().ok()?])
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
    let no_run = cargo::nextest(&crates, &["--no-run"]);
    let build = spawn::log_path(&root, "slowest-build")?;
    let (code, text) = spawn::logged(&mut sandboxed(&root, BUILD, &[], &no_run), &build)?;
    if code != 0 {
        say!(out, "slowest: build failed\n{}", spawn::tail(&text, TAIL));
        return Ok(code_byte(code));
    }
    // The sandbox can write below `.target` only.
    let logs = [".target/logs/slowest-1.log", ".target/logs/slowest-2.log"];
    let folder = root.join(".target/logs");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let run = cargo::nextest(&crates, &cargo::RUN);
    let both = spawn::log_path(&root, "slowest")?;
    let (code, text) = spawn::logged(&mut sandboxed(&root, TWICE, &logs, &run), &both)?;
    let Some(codes) = codes(&text).filter(|_| code == 0) else {
        say!(
            out,
            "slowest: the sandbox failed\n{}",
            spawn::tail(&text, TAIL)
        );
        return Ok(code_byte(code.max(1)));
    };
    let read = |log: &str| {
        let path = root.join(log);
        std::fs::read(&path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|e| format!("cannot read {}: {e}", path.display()))
    };
    let runs = [(codes[0], read(logs[0])?), (codes[1], read(logs[1])?)];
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
            log,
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
    fn tests_run_in_the_sandbox_with_timed_lines() {
        let command = sandboxed(Path::new("/w"), TWICE, &["1", "2"], &["cargo".into()]);
        assert_eq!(command.get_program(), "/w/tools/scripts/dev/sandbox");
        let args: Vec<_> = command.get_args().filter_map(|a| a.to_str()).collect();
        assert_eq!(args[..2], ["env", "NEXTEST_STATUS_LEVEL=pass"]);
        assert_eq!(args[5..10], [TWICE, "sh", "1", "2", "cargo"]);
    }

    #[test]
    fn twice_runs_both_and_reports_each_code() {
        let dir = std::env::temp_dir().join(format!("kit-twice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Each run waits for the other's file, so they must overlap; the later one fails.
        let script = r#"n=0; mkdir a 2>/dev/null || { mkdir b; n=3; }
i=0; until [ -d a ] && [ -d b ]; do i=$((i + 1)); [ $i -lt 500 ] || exit 9; sleep 0.01; done
echo "ran $1"; exit $n"#;
        let out = Command::new("sh")
            .current_dir(&dir)
            .args([
                "-c", TWICE, "sh", "1.log", "2.log", "sh", "-c", script, "x", "y",
            ])
            .output()
            .unwrap();
        let mut found = codes(&String::from_utf8_lossy(&out.stdout)).unwrap();
        found.sort_unstable();
        let logs = ["1.log", "2.log"].map(|l| std::fs::read_to_string(dir.join(l)).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, [0, 3]);
        assert_eq!(logs, ["ran y\n", "ran y\n"]);
    }

    #[test]
    fn both_runs_can_be_interrupted() {
        let out = Command::new("sh")
            .args(["-c", TWICE, "sh", "/dev/null", "/dev/null"])
            .args(["sh", "-c", "kill -INT $$; exit 7"])
            .output()
            .unwrap();
        assert_eq!(
            codes(&String::from_utf8_lossy(&out.stdout)),
            Some([130, 130])
        );
    }

    #[test]
    fn a_sandbox_that_prints_no_codes_is_not_a_pass() {
        assert_eq!(codes("warning\n0 100\n"), Some([0, 100]));
        assert_eq!(codes("sandbox: no bwrap\n"), None);
        assert_eq!(codes(""), None);
    }
}
