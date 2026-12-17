//! Count journey skips apart from passes.
//!
//! Reads logs (arguments, or stdin) containing `journey-skip: <case>: needs <cap>: <why>` lines,
//! prints each skip and a one-line total, and writes the total to the GitHub step summary when
//! available. A skip is never a pass: exit status is 0 only so the caller decides; pass
//! `--fail-on-skip` to make any skip fail (smoke and release gates).

use super::step_summary;
use crate::common::rx::re;
use std::io::Read;
use std::process::ExitCode;

#[derive(Debug, PartialEq)]
pub struct Skip {
    pub case: String,
    pub cap: String,
    pub why: String,
}

pub fn skips(text: &str) -> Vec<Skip> {
    let mark = re(r"^journey-skip: ([^:]+): needs ([^:]+): (.*)$");

    text.lines()
        .filter_map(|line| mark.captures(line))
        .map(|found| Skip {
            case: found[1].to_string(),
            cap: found[2].to_string(),
            why: found[3].to_string(),
        })
        .collect()
}

pub fn summary(found: &[Skip]) -> String {
    if found.is_empty() {
        return "journey skips: 0".to_string();
    }

    let mut lines = vec![format!(
        "journey skips: {} (SKIPPED, not passed)",
        found.len()
    )];
    lines.extend(
        found
            .iter()
            .map(|skip| format!("  {}: needs {}: {}", skip.case, skip.cap, skip.why)),
    );

    lines.join("\n")
}

fn texts(logs: &[String]) -> Result<Vec<String>, String> {
    if logs.is_empty() {
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|error| format!("stdin: {error}"))?;

        return Ok(vec![String::from_utf8_lossy(&bytes).into_owned()]);
    }

    logs.iter()
        .map(|path| {
            std::fs::read(path)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .map_err(|error| format!("{path}: {error}"))
        })
        .collect()
}

pub fn run(args: &[String]) -> ExitCode {
    let mut logs = Vec::new();
    let mut fail_on_skip = false;

    for arg in args {
        match arg.as_str() {
            "--fail-on-skip" => fail_on_skip = true,
            flag if flag.starts_with('-') && flag != "-" => {
                eprintln!("usage: stilra-dev journey-skips [--fail-on-skip] [LOG...]");
                eprintln!("journey-skips: error: unrecognized argument: {flag}");

                return ExitCode::from(2);
            }
            log => logs.push(log.to_string()),
        }
    }

    let found = match texts(&logs) {
        Ok(texts) => texts
            .iter()
            .flat_map(|text| skips(text))
            .collect::<Vec<_>>(),
        Err(message) => return crate::common::finish(Err(message)),
    };
    let report = summary(&found);
    println!("{report}");

    if let Err(message) = step_summary::append(&format!("```\n{report}\n```\n")) {
        return crate::common::finish(Err(message));
    }

    if fail_on_skip && !found.is_empty() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::{skips, summary};

    #[test]
    fn counts_marked_lines_only() {
        let text = "ok\njourney-skip: a: needs pipewire: no socket\n\
                    dmabuf skipped\njourney-skip: b: needs udmabuf: no /dev/udmabuf\n";
        let found = skips(text);

        assert_eq!(
            found.iter().map(|s| s.case.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(summary(&found).contains("2 (SKIPPED, not passed)"));
        assert!(summary(&found).contains("  b: needs udmabuf: no /dev/udmabuf"));
    }

    #[test]
    fn summary_reports_zero_when_nothing_skipped() {
        assert_eq!(summary(&[]), "journey skips: 0");
    }
}
