//! Command line of a bench target.

use std::fmt;
use std::time::Duration;

/// A command-line argument the harness does not accept.
#[derive(Debug)]
pub struct UsageError(pub String);

impl fmt::Display for UsageError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.0)
    }
}

pub const USAGE: &str = "usage: BENCH [FILTER] [--exact] [--list] [--json] [--iters N] \
                         [--samples N] [--sample-ms N] [--warmup-ms N] [--counters] [--pin CPUS]";

#[derive(Clone, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent command-line flags"
)]
pub struct Options {
    /// Substring of the names to run; the whole name with `exact`.
    pub filter: Option<String>,
    pub exact: bool,
    pub list: bool,
    pub json: bool,
    /// Iterations per sample; calibrated when unset.
    pub iters: Option<u64>,
    pub samples: usize,
    pub sample: Duration,
    pub warmup: Duration,
    /// Also count allocations, context switches and syscalls per iteration.
    pub counters: bool,
    /// CPUs to pin the process to (`2`, `2,3`, `2-5`).
    pub pin: Option<Vec<usize>>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            filter: None,
            exact: false,
            list: false,
            json: false,
            iters: None,
            samples: 15,
            sample: Duration::from_millis(10),
            warmup: Duration::from_millis(100),
            counters: false,
            pin: None,
        }
    }
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, UsageError> {
        let mut options = Options::default();
        let mut rest = args.iter();

        while let Some(arg) = rest.next() {
            let mut number = |name: &str| -> Result<u64, UsageError> {
                rest.next()
                    .and_then(|text| text.parse().ok())
                    .filter(|value| *value > 0)
                    .ok_or_else(|| UsageError(format!("{name} takes a positive number")))
            };

            match arg.as_str() {
                "--exact" => options.exact = true,
                "--list" => options.list = true,
                "--json" => options.json = true,
                "--counters" => options.counters = true,
                "--pin" => {
                    let list = rest.next().map(String::as_str).unwrap_or_default();
                    options.pin = Some(parse_cpus(list).ok_or_else(|| {
                        UsageError("--pin takes CPU numbers like 2, 2,3 or 2-5".into())
                    })?);
                }
                // `cargo bench` passes `--bench` to every target.
                "--bench" => {}
                "--iters" => options.iters = Some(number(arg)?),
                "--samples" => options.samples = number(arg)? as usize,
                "--sample-ms" => options.sample = Duration::from_millis(number(arg)?),
                "--warmup-ms" => options.warmup = Duration::from_millis(number(arg)?),
                flag if flag.starts_with('-') => {
                    return Err(UsageError(format!("unknown option {flag}")));
                }
                filter if options.filter.is_none() => options.filter = Some(filter.to_owned()),
                extra => return Err(UsageError(format!("unexpected argument {extra}"))),
            }
        }

        Ok(options)
    }

    pub fn selects(&self, name: &str) -> bool {
        match &self.filter {
            None => true,
            Some(filter) if self.exact => name == filter,
            Some(filter) => name.contains(filter.as_str()),
        }
    }
}

/// CPU numbers of `2,4-6`, ascending; `None` when empty or malformed.
fn parse_cpus(text: &str) -> Option<Vec<usize>> {
    let mut cpus = Vec::new();

    for part in text.split(',') {
        let (head, tail) = part.split_once('-').unwrap_or((part, part));
        let (first, last): (usize, usize) = (head.parse().ok()?, tail.parse().ok()?);

        if first > last || last >= 1024 {
            return None;
        }

        cpus.extend(first..=last);
    }

    cpus.sort_unstable();
    cpus.dedup();

    Some(cpus)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, UsageError> {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        Options::parse(&args)
    }

    #[test]
    fn filters_select_by_substring_or_exact_name() {
        let options = parse("json/ --bench --samples 3").unwrap();
        assert!(options.selects("json/parse") && !options.selects("text/wrap"));
        assert_eq!(options.samples, 3);
        let exact = parse("json/parse --exact").unwrap();
        assert!(exact.selects("json/parse") && !exact.selects("json/parse-big"));
    }

    #[test]
    fn bad_arguments_are_rejected() {
        for line in [
            "--iters 0",
            "--samples",
            "--fast",
            "a b",
            "--pin",
            "--pin 3-1",
            "--pin x",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn counters_and_pin_options_parse() {
        let options = parse("--counters --pin 5,2-3").unwrap();
        assert!(options.counters);
        assert_eq!(options.pin, Some(vec![2, 3, 5]));
        assert!(!parse("x").unwrap().counters);
    }
}
