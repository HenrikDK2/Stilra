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
                         [--samples N] [--sample-ms N] [--warmup-ms N]";

#[derive(Clone, Debug)]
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
        for line in ["--iters 0", "--samples", "--fast", "a b"] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}
