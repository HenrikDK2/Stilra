//! Functions and source lines of code addresses, read from binutils' addr2line.
//!
//! addr2line reads all debug information of a binary on every run, seconds for a large one, and
//! hardly notices how many addresses it is asked. So a report first collects the addresses of
//! all its sections in [`Requests`] and then runs once per binary.

use crate::perf::{command, parse_address, splitlines, valid_module_path};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsStr;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Runs at the same time: each holds the debug information of its binary in memory.
const MAX_RUNS: usize = 4;

/// One function of an inline chain and its `file:line`, as addr2line prints them.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub function: String,
    pub place: String,
}

/// The named functions at each answered address, innermost first.
pub type Chains = HashMap<i128, Vec<Frame>>;

/// Why a binary has no names.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    InvalidPath,
    /// addr2line failed, with what it said about it.
    Tool(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidPath => "invalid symbol module path",
            Self::Tool(said) if said.is_empty() => "addr2line failed",
            Self::Tool(said) => said,
        })
    }
}

/// Look up `addresses` in `binary`.
fn lookup(binary: &Path, addresses: &[i128]) -> Result<Chains, Failure> {
    output(binary, addresses).map(|text| parse(&text))
}

/// What addr2line prints for `addresses`.
pub fn output(binary: &Path, addresses: &[i128]) -> Result<String, Failure> {
    if !valid_module_path(binary) {
        return Err(Failure::InvalidPath);
    }

    let mut input = String::with_capacity(addresses.len() * 9);

    for address in addresses {
        // Writing to a `String` cannot fail.
        writeln!(input, "{address:x}").unwrap_or_default();
    }

    let mut argv = ["addr2line", "-a", "-f", "-i", "-C", "-e"]
        .map(OsStr::new)
        .to_vec();
    argv.push(binary.as_os_str());
    let result = command(&argv, Some(&input));

    if result.returncode == 0 {
        Ok(result.stdout)
    } else {
        Err(Failure::Tool(result.stderr.trim().to_owned()))
    }
}

/// Read [`output`]: an address line, then a function line and a place line per chain entry.
pub fn parse(output: &str) -> Chains {
    let mut chains = Chains::new();
    let mut lines = splitlines(output).into_iter();
    let mut current = None;

    while let Some(line) = lines.next() {
        if let Some(address) = parse_address(line) {
            current = Some(address);
            continue;
        }

        let place = lines.next().unwrap_or("??:0");

        if let (Some(address), true) = (current, line != "??") {
            chains.entry(address).or_default().push(Frame {
                function: line.to_owned(),
                place: place.to_owned(),
            });
        }
    }

    chains
}

/// Addresses to look up, by the binary that holds their debug information.
#[derive(Default)]
pub struct Requests(BTreeMap<PathBuf, BTreeSet<i128>>);

impl Requests {
    pub fn add(&mut self, binary: &Path, addresses: impl IntoIterator<Item = i128>) {
        self.0
            .entry(binary.to_path_buf())
            .or_default()
            .extend(addresses);
    }

    /// Look everything up, several binaries at a time.
    pub fn answer(self) -> Answers {
        let helpers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(MAX_RUNS)
            .min(self.0.len())
            .saturating_sub(1);
        let waiting = Mutex::new(self.0.into_iter());
        let answers = Mutex::new(HashMap::new());
        let work = || {
            loop {
                let next = lock(&waiting).next();
                let Some((binary, addresses)) = next else {
                    return;
                };

                let addresses: Vec<i128> = addresses.into_iter().collect();
                let answer = lookup(&binary, &addresses);
                lock(&answers).insert(binary, answer);
            }
        };

        std::thread::scope(|scope| {
            for _ in 0..helpers {
                // Without another thread this one does all the work.
                if let Err(error) = std::thread::Builder::new().spawn_scoped(scope, work) {
                    stilra_log::debug!("profile", "one addr2line thread fewer: {error}");
                }
            }

            work();
        });

        Answers(
            answers
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What addr2line said about each requested binary.
#[derive(Default)]
pub struct Answers(HashMap<PathBuf, Result<Chains, Failure>>);

impl Answers {
    /// `None` for a binary nobody asked about.
    pub fn of(&self, binary: &Path) -> Option<Result<&Chains, &Failure>> {
        self.0.get(binary).map(Result::as_ref)
    }
}

#[cfg(test)]
mod tests;
