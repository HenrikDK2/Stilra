//! `speed`: wall-time harness for the dev loop. Writes `.target/speed/latest.tsv`
//! (metric, seconds, note) and prints the same table.
//!
//! Default items: hook latency, warm lint/docs/affected, launcher overhead, incremental
//! compiles and the rebuild after a commit. `--quick` keeps only the first three groups,
//! `--tests` adds the crate test run, `--ci` adds the last successful staging run per workflow,
//! `--session` adds the per-tool session cost (cold compile × P(built) + calls × latency).

mod calls;
mod ci;
mod compile;
mod guard;
mod hooks;
mod rows;
mod session;
mod snapshot;
mod tools;

use crate::Command;
use rows::{Row, table, write_tsv};
use std::path::PathBuf;
use std::process::ExitCode;

pub const COMMANDS: &[Command] = &[Command {
    name: "speed",
    help: "dev-loop wall times to .target/speed/latest.tsv: [--quick] [--tests] [--ci] [--session] [--out PATH]",
    run,
}];

const DEFAULT_OUT: &str = ".target/speed/latest.tsv";

#[expect(clippy::struct_excessive_bools, reason = "one flag per CLI switch")]
struct Options {
    quick: bool,
    tests: bool,
    ci: bool,
    session: bool,
    out: PathBuf,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        quick: false,
        tests: false,
        ci: false,
        session: false,
        out: PathBuf::from(DEFAULT_OUT),
    };
    let mut iterator = args.iter();

    while let Some(arg) = iterator.next() {
        match arg.as_str() {
            "--quick" => options.quick = true,
            "--tests" => options.tests = true,
            "--ci" => options.ci = true,
            "--session" => options.session = true,
            "--out" => {
                options.out = iterator.next().ok_or("--out needs a path")?.into();
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    Ok(options)
}

fn progress(title: &str) {
    eprintln!("speed: {title}");
}

fn collect(options: &Options) -> Vec<Row> {
    let mut rows = Vec::new();

    progress("hook latency");
    rows.extend(hooks::measure());
    progress("warm lint, check-docs, affected");
    rows.extend(tools::warm_checks());
    progress("launcher overhead");
    rows.push(tools::launcher());

    if !options.quick {
        match snapshot::create(crate::common::repo::root()) {
            Ok(snapshot) => {
                progress("incremental compiles");
                rows.extend(compile::incremental(snapshot.path()));
                progress("rebuild after commit");
                rows.push(compile::after_commit(snapshot.path()));
            }
            Err(error) => rows.push(Row::failed(
                "incremental compiles and commit rebuild",
                error,
            )),
        }
    }

    if options.tests {
        progress("crate tests");
        rows.push(tools::crate_tests());
    }

    if options.ci {
        progress("staging CI");
        rows.extend(ci::measure());
    }

    if options.session {
        progress("session cost");
        rows.extend(session::measure());
    }

    rows
}

pub fn run(args: &[String]) -> ExitCode {
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("speed: {error}");

            return ExitCode::from(2);
        }
    };

    let rows = collect(&options);
    print!("{}", table(&rows));

    match write_tsv(&options.out, &rows) {
        Ok(()) => {
            eprintln!("speed: wrote {}", options.out.display());

            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("speed: {error}");

            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_parse() {
        let args: Vec<String> = ["--quick", "--ci", "--session", "--out", "x.tsv"]
            .map(String::from)
            .into();
        let options = parse(&args).unwrap();

        assert!(options.quick && options.ci && options.session && !options.tests);
        assert_eq!(options.out, PathBuf::from("x.tsv"));
        assert!(parse(&["--nope".to_string()]).is_err());
    }
}
