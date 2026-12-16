//! Command-line parsing: one subcommand, its positional argument and its flags.

pub const USAGE: &str = "usage: stilra-profile COMMAND [ARGS]

Record or analyze a Stilra desktop profile.

commands:
  record DURATION [--perf | --no-perf] [--workload NAME] [--no-zip]
                     record for DURATION seconds (optional `s` suffix, at most 86400)
  start [--perf | --no-perf] [--workload NAME]
                     start recording in the background and print the capture directory
  stop [--no-zip]    stop recording and print the capture directory
  status             print the active capture, or `inactive`
  trim               drop the rolling recording kept so far
  bundle DIRECTORY   write the upload ZIP of a capture
  report DIRECTORY   rebuild report.md and report.json of a capture
";

/// What one subcommand accepts.
struct Spec {
    name: &'static str,
    /// Name of the one required positional argument, if any.
    positional: Option<&'static str>,
    /// `--perf`, `--no-perf` and `--workload NAME`.
    recording: bool,
    /// `--no-zip`.
    zip: bool,
}

const SPECS: [Spec; 8] = [
    spec("record", Some("DURATION"), true, true),
    spec("start", None, true, false),
    spec("stop", None, false, true),
    spec("status", None, false, false),
    spec("trim", None, false, false),
    spec("bundle", Some("DIRECTORY"), false, false),
    spec("report", Some("DIRECTORY"), false, false),
    // The detached collector `start` spawns.
    spec("_worker", None, true, false),
];

const fn spec(
    name: &'static str,
    positional: Option<&'static str>,
    recording: bool,
    zip: bool,
) -> Spec {
    Spec {
        name,
        positional,
        recording,
        zip,
    }
}

/// A parsed subcommand line.
#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    pub command: &'static str,
    pub positional: Option<String>,
    pub perf: bool,
    pub workload: Option<String>,
    pub no_zip: bool,
}

/// `Ok(None)` asks for the usage text (`-h`, `--help`).
pub(super) fn parse(argv: &[String]) -> Result<Option<Parsed>, String> {
    let Some(first) = argv.first() else {
        return Err("missing command".into());
    };

    if is_help(first) {
        return Ok(None);
    }

    let spec = SPECS
        .iter()
        .find(|spec| spec.name == first)
        .ok_or_else(|| format!("unknown command {first:?}"))?;
    let mut parsed = Parsed {
        command: spec.name,
        ..Parsed::default()
    };
    let mut rest = argv[1..].iter();

    while let Some(word) = rest.next() {
        if is_help(word) {
            return Ok(None);
        }

        let (flag, inline) = match word.split_once('=') {
            Some((flag, value)) if word.starts_with("--") => (flag, Some(value.to_owned())),
            _ => (word.as_str(), None),
        };

        match flag {
            "--perf" | "--no-perf" if spec.recording && inline.is_none() => {
                parsed.perf = flag == "--perf";
            }
            "--workload" if spec.recording => {
                let value = inline.or_else(|| rest.next().cloned());
                parsed.workload = Some(value.ok_or("--workload needs a NAME")?);
            }
            "--no-zip" if spec.zip && inline.is_none() => parsed.no_zip = true,
            _ if word.starts_with('-') && word.len() > 1 => {
                return Err(format!("{}: unknown option {word}", spec.name));
            }
            _ if spec.positional.is_some() && parsed.positional.is_none() => {
                parsed.positional = Some(word.clone());
            }
            _ => return Err(format!("{}: unexpected argument {word:?}", spec.name)),
        }
    }

    if let Some(name) = spec.positional
        && parsed.positional.is_none()
    {
        return Err(format!("{} needs {name}", spec.name));
    }

    Ok(Some(parsed))
}

fn is_help(word: &str) -> bool {
    word == "-h" || word == "--help"
}

/// Seconds in (0, 86400], with an optional `s` suffix.
pub fn duration(text: &str) -> Option<f64> {
    let seconds: f64 = text.strip_suffix('s').unwrap_or(text).trim().parse().ok()?;

    (seconds.is_finite() && seconds > 0.0 && seconds <= 86400.0).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Result<Option<Parsed>, String> {
        let argv: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&argv)
    }

    #[test]
    fn subcommands_take_their_flags_and_positional() {
        let parsed = run("record 30s --perf --workload=idle --no-zip")
            .unwrap()
            .unwrap();
        assert_eq!(parsed.command, "record");
        assert_eq!(parsed.positional.as_deref(), Some("30s"));
        assert!(parsed.perf && parsed.no_zip);
        assert_eq!(parsed.workload.as_deref(), Some("idle"));

        let parsed = run("start --perf --no-perf --workload x").unwrap().unwrap();
        assert!(!parsed.perf);
        assert_eq!(parsed.workload.as_deref(), Some("x"));
        assert_eq!(
            run("report dir").unwrap().unwrap().positional.as_deref(),
            Some("dir")
        );
        assert_eq!(run("status --help").unwrap(), None);
        assert_eq!(run("-h").unwrap(), None);
    }

    #[test]
    fn invalid_lines_are_errors() {
        for line in [
            "",
            "ab",
            "record",
            "stop --perf",
            "status extra",
            "report a b",
            "start --workload",
        ] {
            assert!(run(line).is_err(), "{line}");
        }
    }

    #[test]
    fn durations_are_bounded_seconds() {
        assert_eq!(duration("10s"), Some(10.0));
        assert_eq!(duration("0.5"), Some(0.5));
        assert_eq!(duration("0"), None);
        assert_eq!(duration("nan"), None);
        assert_eq!(duration("86401"), None);
    }
}
