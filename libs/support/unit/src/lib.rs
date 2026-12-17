//! Unit tests compiled into their library under a feature and run by one harness binary.
//!
//! A crate's `#[cfg(test)]` unit tests make cargo compile the whole crate a second time as a
//! libtest target. A large crate instead marks its tests `#[stilra_unit::test]` behind a feature,
//! and one `harness = false` integration test calls [`main`]: the library is compiled once for
//! that binary and the crate's other integration tests. The harness speaks the libtest command
//! line and output that `cargo test` and nextest use (filters, `--exact`, `--skip`, `--ignored`,
//! `--include-ignored`, `--list --format terse`, `--test-threads`).

mod args;
mod panics;
mod run;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

pub use stilra_unit_macros::test;

/// One registered test; written by `#[stilra_unit::test]`.
pub struct Test {
    /// `module_path!()` of the test; its first segment (the crate) is dropped from the name.
    pub module: &'static str,
    pub name: &'static str,
    pub run: fn() -> Result<(), String>,
    /// `Some(reason)` for `#[ignore]` (empty when none was given).
    pub ignore: Option<&'static str>,
    pub should_panic: ShouldPanic,
}

impl Test {
    /// The libtest name: module path below the crate root, then the function.
    pub fn path(&self) -> String {
        match self.module.split_once("::") {
            Some((_, below)) => format!("{below}::{}", self.name),
            None => self.name.to_owned(),
        }
    }
}

/// `#[should_panic]` and its optional expected message substring.
#[derive(Clone, Copy)]
pub enum ShouldPanic {
    No,
    Yes,
    With(&'static str),
}

/// A test's return value: `()` or a `Result` whose error fails the test, as libtest's
/// `Termination`.
pub trait Report {
    fn report(self) -> Result<(), String>;
}

impl Report for () {
    fn report(self) -> Result<(), String> {
        Ok(())
    }
}

impl<E: std::fmt::Debug> Report for Result<(), E> {
    fn report(self) -> Result<(), String> {
        self.map_err(|error| format!("Error: {error:?}"))
    }
}

static TESTS: Mutex<Vec<Test>> = Mutex::new(Vec::new());
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Called before `main` by each test's registration.
pub fn register(test: Test) {
    TESTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(test);
}

/// True inside the unit-test harness: library code that libtest unit tests saw as `cfg(test)`
/// asks this instead, since the same build also serves the crate's integration tests.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// Runs the registered tests per the libtest command line and exits with libtest's status.
pub fn main() -> ! {
    ACTIVE.store(true, Ordering::Relaxed);
    let args = match args::Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(101);
        }
    };
    let mut tests = std::mem::take(&mut *TESTS.lock().unwrap_or_else(|e| e.into_inner()));
    tests.sort_by_cached_key(Test::path);
    std::process::exit(run::run(&args, tests))
}
