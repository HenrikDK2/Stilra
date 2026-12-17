//! The libtest command line subset that `cargo test`, nextest and CI scripts pass.

/// Which `#[ignore]` tests run: none (default), only them, or them too.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ignored {
    Skip,
    Only,
    Include,
}

/// Flags and options; `quiet` and `nocapture` only change output.
#[derive(Clone)]
pub(crate) struct Args {
    pub(crate) filters: Vec<String>,
    pub(crate) skip: Vec<String>,
    pub(crate) exact: bool,
    pub(crate) list: bool,
    pub(crate) ignored: Ignored,
    pub(crate) output: Output,
    pub(crate) threads: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Output {
    pub(crate) quiet: bool,
    pub(crate) nocapture: bool,
}

impl Args {
    pub(crate) fn parse(mut raw: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut args = Self {
            filters: Vec::new(),
            skip: Vec::new(),
            exact: false,
            list: false,
            ignored: Ignored::Skip,
            output: Output {
                quiet: false,
                nocapture: std::env::var_os("RUST_TEST_NOCAPTURE").is_some(),
            },
            threads: default_threads(),
        };
        while let Some(arg) = raw.next() {
            let (flag, inline) = match arg.split_once('=') {
                Some((flag, value)) if flag.starts_with("--") => {
                    (flag.to_owned(), Some(value.to_owned()))
                }
                _ => (arg.clone(), None),
            };
            let mut value = || {
                inline
                    .clone()
                    .or_else(|| raw.next())
                    .ok_or(format!("{flag} needs a value"))
            };
            match flag.as_str() {
                "--exact" => args.exact = true,
                "--list" => args.list = true,
                "--ignored" => args.ignored = Ignored::Only,
                "--include-ignored" => args.ignored = Ignored::Include,
                "-q" | "--quiet" => args.output.quiet = true,
                "--skip" => args.skip.push(value()?),
                "--test-threads" => {
                    args.threads = value()?
                        .parse()
                        .map_err(|_| "--test-threads needs a number")?;
                }
                // Only panic messages are captured (stable Rust cannot capture prints); one plain
                // output format; `--format terse` only matters with `--list`.
                "--nocapture" | "--no-capture" => args.output.nocapture = true,
                "--show-output" | "--report-time" => {}
                "--format" | "--color" | "-Z" | "--logfile" => drop(value()?),
                "--bench" | "--test" | "--force-run-in-process" => {}
                _ if flag.starts_with('-') => return Err(format!("unsupported option {flag}")),
                _ => args.filters.push(arg),
            }
        }
        Ok(args)
    }

    pub(crate) fn selects(&self, path: &str) -> bool {
        let matches = |pattern: &String| {
            if self.exact {
                path == pattern
            } else {
                path.contains(pattern.as_str())
            }
        };
        (self.filters.is_empty() || self.filters.iter().any(matches))
            && !self.skip.iter().any(matches)
    }
}

fn default_threads() -> usize {
    std::env::var("RUST_TEST_THREADS")
        .ok()
        .and_then(|threads| threads.parse().ok())
        .or_else(|| std::thread::available_parallelism().ok().map(usize::from))
        .unwrap_or(1)
        .max(1)
}

#[cfg(test)]
mod tests;
