//! Parser definitions of `cli.py`, with argparse's rendered usage and help.

use super::args::{Arg, Kind, Spec};

pub const COMMANDS: [&str; 8] = [
    "record", "start", "stop", "status", "trim", "bundle", "report", "ab",
];

pub const MAIN_USAGE: &str = concat!(
    "usage: stilra-profile [-h]\n",
    "                      {record,start,stop,status,trim,bundle,report,ab} ..."
);

pub const MAIN_HELP: &str = "usage: stilra-profile [-h]
                      {record,start,stop,status,trim,bundle,report,ab} ...

Record or analyze a Stilra desktop profile.

positional arguments:
  {record,start,stop,status,trim,bundle,report,ab}
    ab                  compare repeated captures per side with run-to-run
                        noise (Welch 95%)

options:
  -h, --help            show this help message and exit
";

/// `float(text)`: surrounding whitespace and digit-separating underscores are allowed.
pub fn py_float(text: &str) -> Option<f64> {
    let text = text.trim();
    let bytes = text.as_bytes();

    for (at, byte) in bytes.iter().enumerate() {
        let digit = |offset: Option<usize>| {
            offset
                .and_then(|offset| bytes.get(offset))
                .is_some_and(u8::is_ascii_digit)
        };

        if *byte == b'_' && !(digit(at.checked_sub(1)) && digit(Some(at + 1))) {
            return None;
        }
    }

    let plain = text.replace('_', "");
    let lower = plain.to_ascii_lowercase();
    let word = lower.trim_start_matches(['+', '-']);

    // Rust also accepts "infinity"/"nan" spellings Python does; reject only what Python rejects.
    if word.starts_with(|first: char| first.is_ascii_alphabetic())
        && !matches!(word, "inf" | "infinity" | "nan")
    {
        return None;
    }

    plain.parse().ok()
}

/// `duration(value)`: seconds in (0, 86400], an optional `s` suffix.
pub fn duration(text: &str) -> Option<f64> {
    let seconds = py_float(text.strip_suffix('s').unwrap_or(text)).unwrap_or(0.0);
    (seconds.is_finite() && seconds > 0.0 && seconds <= 86400.0).then_some(seconds)
}

fn check_duration(text: &str) -> Result<(), String> {
    duration(text)
        .map(|_| ())
        .ok_or_else(|| "expected a duration between 0 and 86400 seconds".into())
}

fn check_float(text: &str) -> Result<(), String> {
    py_float(text)
        .map(|_| ())
        .ok_or_else(|| format!("invalid float value: {}", crate::py::repr_str(text)))
}

const fn flag(
    flags: &'static [&'static str],
    dest: &'static str,
    value: bool,
    group: Option<u8>,
) -> Arg {
    Arg {
        flags,
        dest,
        kind: Kind::Flag(value),
        required: false,
        check: None,
        group,
    }
}

const fn positional(dest: &'static str, check: Option<super::args::Check>) -> Arg {
    Arg {
        flags: &[],
        dest,
        kind: Kind::Positional,
        required: true,
        check,
        group: None,
    }
}

const PERF: Arg = flag(&["--perf"], "perf", true, Some(0));
const NO_PERF: Arg = flag(&["--no-perf"], "perf", false, Some(0));
const WORKLOAD: Arg = Arg {
    flags: &["--workload"],
    dest: "workload",
    kind: Kind::One,
    required: false,
    check: None,
    group: None,
};

const NO_ZIP: Arg = flag(&["--no-zip"], "no_zip", true, None);

pub const WORKER: Spec = Spec {
    prog: "stilra-profile",
    usage: "usage: stilra-profile [-h] [--perf | --no-perf] [--workload WORKLOAD]",
    help: "usage: stilra-profile [-h] [--perf | --no-perf] [--workload WORKLOAD]

options:
  -h, --help           show this help message and exit
  --perf
  --no-perf
  --workload WORKLOAD
",
    args: &[PERF, NO_PERF, WORKLOAD],
};

const RECORD_USAGE: &str =
    "usage: stilra-profile record [-h] [--perf | --no-perf] [--workload WORKLOAD]
                             [--no-zip]
                             duration";

const RECORD: Spec = Spec {
    prog: "stilra-profile record",
    usage: RECORD_USAGE,
    help: "usage: stilra-profile record [-h] [--perf | --no-perf] [--workload WORKLOAD]
                             [--no-zip]
                             duration

positional arguments:
  duration

options:
  -h, --help           show this help message and exit
  --perf
  --no-perf
  --workload WORKLOAD
  --no-zip             skip the upload zip in $HOME
",
    args: &[
        positional("duration", Some(check_duration)),
        PERF,
        NO_PERF,
        WORKLOAD,
        NO_ZIP,
    ],
};

const START: Spec = Spec {
    prog: "stilra-profile start",
    usage: "usage: stilra-profile start [-h] [--perf | --no-perf] [--workload WORKLOAD]",
    help: "usage: stilra-profile start [-h] [--perf | --no-perf] [--workload WORKLOAD]

options:
  -h, --help           show this help message and exit
  --perf
  --no-perf
  --workload WORKLOAD
",
    args: &[PERF, NO_PERF, WORKLOAD],
};

const STOP: Spec = Spec {
    prog: "stilra-profile stop",
    usage: "usage: stilra-profile stop [-h] [--no-zip]",
    help: "usage: stilra-profile stop [-h] [--no-zip]\n\noptions:\n  \
           -h, --help  show this help message and exit\n  --no-zip\n",
    args: &[NO_ZIP],
};

const STATUS: Spec = Spec {
    prog: "stilra-profile status",
    usage: "usage: stilra-profile status [-h]",
    help: "usage: stilra-profile status [-h]\n\noptions:\n  \
           -h, --help  show this help message and exit\n",
    args: &[],
};

const TRIM: Spec = Spec {
    prog: "stilra-profile trim",
    usage: "usage: stilra-profile trim [-h]",
    help: "usage: stilra-profile trim [-h]\n\noptions:\n  \
           -h, --help  show this help message and exit\n",
    args: &[],
};

macro_rules! directory_help {
    () => {
        "\n\npositional arguments:\n  directory\n\noptions:\n  \
         -h, --help  show this help message and exit\n"
    };
}

const BUNDLE: Spec = Spec {
    prog: "stilra-profile bundle",
    usage: "usage: stilra-profile bundle [-h] directory",
    help: concat!(
        "usage: stilra-profile bundle [-h] directory",
        directory_help!()
    ),
    args: &[positional("directory", None)],
};

const REPORT: Spec = Spec {
    prog: "stilra-profile report",
    usage: "usage: stilra-profile report [-h] directory",
    help: concat!(
        "usage: stilra-profile report [-h] directory",
        directory_help!()
    ),
    args: &[positional("directory", None)],
};

const AB_USAGE: &str = "usage: stilra-profile ab [-h] --baseline DIR [DIR ...]
                         --candidate DIR [DIR ...] [--min-percent MIN_PERCENT]
                         [--markdown]";

const AB: Spec = Spec {
    prog: "stilra-profile ab",
    usage: AB_USAGE,
    help: "usage: stilra-profile ab [-h] --baseline DIR [DIR ...]
                         --candidate DIR [DIR ...] [--min-percent MIN_PERCENT]
                         [--markdown]

options:
  -h, --help            show this help message and exit
  --baseline DIR [DIR ...]
  --candidate DIR [DIR ...]
  --min-percent MIN_PERCENT
  --markdown            print a table, not JSON
",
    args: &[
        Arg {
            flags: &["--baseline"],
            dest: "baseline",
            kind: Kind::Many,
            required: true,
            check: None,
            group: None,
        },
        Arg {
            flags: &["--candidate"],
            dest: "candidate",
            kind: Kind::Many,
            required: true,
            check: None,
            group: None,
        },
        Arg {
            flags: &["--min-percent"],
            dest: "min_percent",
            kind: Kind::One,
            required: false,
            check: Some(check_float),
            group: None,
        },
        flag(&["--markdown"], "markdown", true, None),
    ],
};

pub fn spec(command: &str) -> &'static Spec {
    match command {
        "record" => &RECORD,
        "start" => &START,
        "stop" => &STOP,
        "status" => &STATUS,
        "trim" => &TRIM,
        "bundle" => &BUNDLE,
        "report" => &REPORT,
        _ => &AB,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_follow_python() {
        assert_eq!(py_float(" 1_0.5 "), Some(10.5));
        assert_eq!(py_float("1__0"), None);
        assert_eq!(py_float("-Infinity"), Some(f64::NEG_INFINITY));
        assert_eq!(py_float("x"), None);
        assert_eq!(duration("10s"), Some(10.0));
        assert_eq!(duration("0"), None);
        assert_eq!(duration("nan"), None);
    }
}
