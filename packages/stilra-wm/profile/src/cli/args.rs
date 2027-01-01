//! Command-line parsing: one subcommand, its positional argument and its flags.

pub const USAGE: &str = "usage: stilra-profile COMMAND [ARGS]

Record or analyze a Stilra desktop profile.

commands:
  start [--perf | --no-perf] [--workload NAME]
                     start recording in the background and print the capture directory
  stop [--no-zip] [--workload NAME]
                     stop recording and print the capture directory; without NAME it
                     asks for a one-line workload description (Enter skips)
  trim               drop the rolling recording kept so far
  report DIRECTORY [OTHER]
                     rebuild report.md, report.json and scores.json of a capture;
                     with OTHER also scores-pair.json and scores-pair.md ranked by the lower score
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
    /// A second positional argument is accepted.
    peer: bool,
}

const SPECS: [Spec; 5] = [
    spec("start", None, true, false),
    spec("stop", None, false, true),
    spec("trim", None, false, false),
    Spec {
        peer: true,
        ..spec("report", Some("DIRECTORY"), false, false)
    },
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
        peer: false,
    }
}

/// A parsed subcommand line.
#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    pub command: &'static str,
    pub positional: Option<String>,
    /// The second capture of `report A B`.
    pub peer: Option<String>,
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
            "--workload" if spec.recording || spec.name == "stop" => {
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
            _ if spec.peer && parsed.peer.is_none() => parsed.peer = Some(word.clone()),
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn run(line: &str) -> Result<Option<Parsed>, String> {
        let argv: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&argv)
    }

    #[test]
    fn subcommands_take_their_flags_and_positional() {
        let parsed = run("stop --no-zip").unwrap().unwrap();
        assert_eq!(parsed.command, "stop");
        assert!(parsed.no_zip);
        let parsed = run("stop --workload=ten_tabs").unwrap().unwrap();
        assert_eq!(parsed.workload.as_deref(), Some("ten_tabs"));

        let parsed = run("start --perf --no-perf --workload x").unwrap().unwrap();
        assert!(!parsed.perf);
        assert_eq!(parsed.workload.as_deref(), Some("x"));
        assert_eq!(
            run("report dir").unwrap().unwrap().positional.as_deref(),
            Some("dir")
        );
        let pair = run("report a b").unwrap().unwrap();
        assert_eq!(
            (pair.positional.as_deref(), pair.peer.as_deref()),
            (Some("a"), Some("b"))
        );
        assert_eq!(run("trim --help").unwrap(), None);
        assert_eq!(run("-h").unwrap(), None);
    }

    #[test]
    fn invalid_lines_are_errors() {
        for line in [
            "",
            "ab",
            "stop --perf",
            "trim extra",
            "report a b c",
            "start --workload",
        ] {
            assert!(run(line).is_err(), "{line}");
        }
    }
}
