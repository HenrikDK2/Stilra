//! Lists or runs the selected tests with libtest's output lines and exit status.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::args::{Args, Ignored};
use crate::{ShouldPanic, Test};

enum Outcome {
    Passed,
    Failed(String),
    Ignored,
}

/// Shared by the worker threads.
#[derive(Default)]
struct Tally {
    next: AtomicUsize,
    /// Passed, failed, ignored.
    counts: [AtomicUsize; 3],
    failures: Mutex<Vec<(String, String)>>,
}

pub(crate) fn run(args: &Args, tests: Vec<Test>) -> i32 {
    let total = tests.len();
    let selected: Vec<Test> = tests
        .into_iter()
        .filter(|test| args.selects(&test.path()))
        .collect();
    let filtered = total - selected.len();
    if args.list {
        for test in &selected {
            if args.ignored != Ignored::Only || test.ignore.is_some() {
                println!("{}: test", test.path());
            }
        }
        return 0;
    }
    if !args.output.nocapture {
        crate::panics::capture(selected.iter().map(Test::path).collect());
    }
    let plural = if selected.len() == 1 { "" } else { "s" };
    println!("\nrunning {} test{plural}", selected.len());
    let tally = Tally::default();
    std::thread::scope(|scope| {
        for _ in 0..args.threads.min(selected.len()).max(1) {
            scope.spawn(|| work(args, &selected, &tally));
        }
    });
    let [passed, failed, ignored] = tally.counts.map(AtomicUsize::into_inner);
    report_failures(
        tally
            .failures
            .into_inner()
            .unwrap_or_else(|e| e.into_inner()),
    );
    let result = if failed == 0 { "ok" } else { "FAILED" };
    println!(
        "\ntest result: {result}. {passed} passed; {failed} failed; {ignored} ignored; 0 measured; \
         {filtered} filtered out\n"
    );
    if failed == 0 { 0 } else { 101 }
}

/// One worker: takes the next test until none is left.
fn work(args: &Args, selected: &[Test], tally: &Tally) {
    while let Some(test) = selected.get(tally.next.fetch_add(1, Ordering::Relaxed)) {
        let path = test.path();
        let result = outcome(args, test, &path);
        let panic = crate::panics::take(&path);
        let (slot, word) = match result {
            Outcome::Passed => (0, "ok".to_owned()),
            Outcome::Ignored => (2, ignored_word(test)),
            Outcome::Failed(why) => {
                let why = [panic, why].into_iter().filter(|part| !part.is_empty());
                let why = why.collect::<Vec<_>>().join("\n");
                tally
                    .failures
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((path.clone(), why));
                (1, "FAILED".to_owned())
            }
        };
        tally.counts[slot].fetch_add(1, Ordering::Relaxed);
        if !args.output.quiet || slot == 1 {
            let note = match test.should_panic {
                ShouldPanic::No => "",
                _ => " - should panic",
            };
            println!("test {path}{note} ... {word}");
        }
    }
}

fn report_failures(mut failures: Vec<(String, String)>) {
    if failures.is_empty() {
        return;
    }
    failures.sort();
    println!("\nfailures:\n");
    for (path, why) in failures.iter().filter(|(_, why)| !why.is_empty()) {
        println!("---- {path} ----\n{why}\n");
    }
    println!("failures:");
    for (path, _) in &failures {
        println!("    {path}");
    }
}

fn ignored_word(test: &Test) -> String {
    match test.ignore {
        Some(reason) if !reason.is_empty() => format!("ignored, {reason}"),
        _ => "ignored".to_owned(),
    }
}

/// Runs one test on a thread named after it, as libtest does, so a panic names the test and
/// only fails that test.
fn outcome(args: &Args, test: &Test, path: &str) -> Outcome {
    let runs = match test.ignore {
        Some(_) => args.ignored != Ignored::Skip,
        None => args.ignored != Ignored::Only,
    };
    if !runs {
        return Outcome::Ignored;
    }
    let thread = std::thread::Builder::new()
        .name(path.to_owned())
        .spawn(test.run);
    let joined = match thread {
        Ok(thread) => thread.join(),
        Err(error) => return Outcome::Failed(format!("could not start the test thread: {error}")),
    };
    match (joined, test.should_panic) {
        (Ok(Ok(())), ShouldPanic::No) | (Err(_), ShouldPanic::Yes) => Outcome::Passed,
        (Ok(Err(error)), _) => Outcome::Failed(error),
        (Ok(Ok(())), _) => Outcome::Failed("note: test did not panic as expected".to_owned()),
        (Err(_), ShouldPanic::No) => Outcome::Failed(String::new()),
        (Err(payload), ShouldPanic::With(expected)) => {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("");
            if message.contains(expected) {
                return Outcome::Passed;
            }
            Outcome::Failed(format!(
                "note: panic did not contain expected string\n      panic message: {message:?}\n \
                 expected substring: {expected:?}"
            ))
        }
    }
}

#[test]
fn exact_execution_observes_ignore_panics_and_results() {
    let execute = |line: &str| {
        let args = Args::parse(line.split_whitespace().map(str::to_owned)).unwrap();
        let make = |name, run, ignore, should_panic| Test {
            module: "pkg::cases",
            name,
            run,
            ignore,
            should_panic,
        };
        run(
            &args,
            vec![
                make("pass", || Ok(()), None, ShouldPanic::No),
                make("passed", || Err("failure".into()), None, ShouldPanic::No),
                make(
                    "ignored",
                    || Err("ignored".into()),
                    Some("reason"),
                    ShouldPanic::No,
                ),
                make(
                    "panic",
                    || panic!("expected"),
                    None,
                    ShouldPanic::With("expected"),
                ),
            ],
        )
    };
    for (name, status) in [
        ("cases::pass", 0),
        ("cases::passed", 101),
        ("cases::panic", 0),
        ("cases::ignored", 0),
        ("cases::ignored --ignored", 101),
    ] {
        assert_eq!(execute(&format!("--exact --nocapture {name}")), status);
    }
}
