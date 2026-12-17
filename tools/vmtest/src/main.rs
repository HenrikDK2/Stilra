//! `stilra-vmtest`: NixOS VM test helpers, replacing the former Python modules under nix/tests.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use stilra_tool_common::{Command, finish};
use stilra_vmtest::{diagnostics, guard_run, problems, relay, stress, wait_event};

fn wait_event(args: &[String]) -> ExitCode {
    let Some((pattern, filters)) = args.split_first() else {
        eprintln!("usage: wait-event PATTERN [JOURNALCTL FILTER...]");
        return ExitCode::FAILURE;
    };

    if wait_event::run(pattern, filters) == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn collect(args: &[String]) -> ExitCode {
    let [directory] = args else {
        eprintln!("usage: collect DIRECTORY");
        return ExitCode::FAILURE;
    };

    finish(diagnostics::collect_system(Path::new(directory)).map_err(|error| error.to_string()))
}

fn log_guard(args: &[String]) -> ExitCode {
    let mut directories: Vec<PathBuf> = Vec::new();
    let mut warnings = Ok(Default::default());
    let mut rest = args.iter();

    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--daemon-warnings" => {
                warnings =
                    guard_run::parse_daemon_warnings(rest.next().map_or("{}", String::as_str))
            }
            directory => directories.push(PathBuf::from(directory)),
        }
    }

    finish(warnings.and_then(|warnings| guard_run::run(directories, warnings)))
}

fn stress(args: &[String]) -> ExitCode {
    let [seed] = args else {
        eprintln!("usage: stress SEED");
        return ExitCode::FAILURE;
    };

    finish(stress::run(Path::new(seed)))
}

const COMMANDS: [Command; 6] = [
    Command {
        name: "wait-event",
        help: "wait-event PATTERN [FILTER...]: wait for a journal record in the guest",
        run: wait_event,
    },
    Command {
        name: "collect",
        help: "collect DIR: write failure-only session diagnostics",
        run: collect,
    },
    Command {
        name: "problems",
        help: "problems [--level LEVEL]: warnings and errors of the latest session",
        run: |args| finish(problems::run(args)),
    },
    Command {
        name: "log-guard",
        help: "log-guard [--daemon-warnings JSON] DIR...: scan private logs over a line protocol",
        run: log_guard,
    },
    Command {
        name: "wait-text",
        help: "wait-text FILE TEXT [SECONDS]: wait for text in a log file",
        run: |args| finish(relay::run(args)),
    },
    Command {
        name: "stress",
        help: "stress SEED: verify the real stress pipeline in the stress guest",
        run: stress,
    },
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.split_first().and_then(|(name, rest)| {
        COMMANDS
            .iter()
            .find(|command| command.name == name)
            .map(|command| (command, rest))
    }) {
        Some((command, rest)) => (command.run)(rest),
        None => {
            for command in &COMMANDS {
                eprintln!("{}", command.help);
            }

            ExitCode::FAILURE
        }
    }
}
