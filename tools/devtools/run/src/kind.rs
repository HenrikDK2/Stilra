//! Classify the executable, following wrappers that name a command in argv.

use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// `cargo check`, `clippy` or `build`.
    Build,
    /// `cargo nextest` or `cargo test`.
    Test,
    /// `git diff`; the index is that of the `diff` word.
    Diff(usize),
    /// `git status`, `log` or `show`; the index is that of the subcommand.
    Git(usize),
    /// `cargo fmt` that writes.
    Fmt,
    Other,
}

/// The first argument from `from` on that is a subcommand rather than an option.
fn subcommand(args: &[String], from: usize) -> Option<(usize, &str)> {
    let mut at = from;
    while let Some(arg) = args.get(at) {
        if [
            "-C",
            "-c",
            "-Z",
            "--config",
            "--color",
            "--git-dir",
            "--work-tree",
        ]
        .contains(&arg.as_str())
        {
            at += 2;
        } else if arg.starts_with(['-', '+']) {
            at += 1;
        } else {
            return Some((at, arg));
        }
    }
    None
}

/// Whether the command is a full gate (`stilra-dev gate`, `just gate`, or `cargo xtask gate`),
/// wherever it sits behind wrappers.
pub fn is_gate(args: &[String]) -> bool {
    let Some((at, program)) = executable(args) else {
        return false;
    };

    match (program, subcommand(args, at + 1)) {
        ("stilra-dev" | "just", Some((_, "gate"))) => true,
        ("cargo", Some((xtask, "xtask"))) => {
            subcommand(args, xtask + 1).is_some_and(|(_, name)| name == "gate")
        }
        _ => false,
    }
}

fn env_command(args: &[String], mut at: usize) -> Option<usize> {
    while let Some(word) = args.get(at) {
        at += match word.as_str() {
            "-u" | "--unset" | "-C" | "--chdir" => 2,
            "--" | "-" | "-i" | "--ignore-environment" => 1,
            word if word.starts_with("--unset=") || word.starts_with("--chdir=") => 1,
            word if !word.starts_with('-') && word.contains('=') => 1,
            word if !word.starts_with('-') => return Some(at),
            _ => return None,
        };
    }
    None
}

fn executable(args: &[String]) -> Option<(usize, &str)> {
    let mut at = 0;
    loop {
        let word = args.get(at)?;
        let program = Path::new(word).file_name()?.to_str()?;
        at = match program {
            "env" => env_command(args, at + 1)?,
            "nix" => {
                let (sub, "develop" | "shell") = subcommand(args, at + 1)? else {
                    return None;
                };

                let command = args[sub + 1..]
                    .iter()
                    .position(|arg| matches!(arg.as_str(), "-c" | "--command"))?;
                sub + 2 + command
            }
            "dev-env" | "execute" if word.contains("tools/devtools/") => at + 1,
            "dev" if word.contains("tools/scripts/dev/") => at + 1,
            _ => return Some((at, program)),
        };
    }
}

pub fn detect(args: &[String]) -> Kind {
    let Some((at, program)) = executable(args) else {
        return Kind::Other;
    };

    match (program, subcommand(args, at + 1)) {
        ("cargo", Some((_, "check" | "c" | "clippy" | "build" | "b"))) => Kind::Build,
        ("cargo", Some((_, "nextest" | "test" | "t"))) => Kind::Test,
        ("journey-boot", _) => Kind::Test,
        ("git", Some((diff, "diff"))) => Kind::Diff(diff),
        ("git", Some((at, "status" | "log" | "show"))) => Kind::Git(at),
        ("cargo", Some((fmt, "fmt"))) if !args[fmt + 1..].iter().any(|a| a == "--check") => {
            Kind::Fmt
        }
        _ => Kind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(line: &str) -> Kind {
        let args: Vec<String> = line.split(' ').map(str::to_string).collect();
        detect(&args)
    }

    #[test]
    fn finds_the_command_behind_wrappers_and_options() {
        assert_eq!(of("cargo check -p a"), Kind::Build);
        assert_eq!(of("nix develop -c cargo +stable clippy"), Kind::Build);
        assert_eq!(of("/x/bin/cargo --color never nextest run"), Kind::Test);
        assert_eq!(of("git -C dir diff --stat"), Kind::Diff(3));
        assert_eq!(of("git log diff"), Kind::Git(1));
        assert_eq!(of("git -C d status"), Kind::Git(3));
        assert_eq!(of("cargo fmt"), Kind::Fmt);
        assert_eq!(of("cargo fmt -- --check"), Kind::Other);
        assert_eq!(of("git branch"), Kind::Other);
        assert_eq!(of("cargo xtask gate"), Kind::Other);
        assert_eq!(of("echo cargo"), Kind::Other);
        assert_eq!(of("echo git diff cargo fmt"), Kind::Other);
        assert_eq!(of("git grep cargo fmt"), Kind::Other);
        assert_eq!(of("env -u git MODE=debug git diff"), Kind::Diff(5));
        assert_eq!(of("nix shell nixpkgs --command env cargo test"), Kind::Test);
    }

    #[test]
    fn only_the_gate_is_queued() {
        let is = |line: &str| is_gate(&line.split(' ').map(str::to_string).collect::<Vec<_>>());
        assert!(is("just gate"));
        assert!(is("tools/scripts/dev/stilra-dev gate"));
        assert!(is("cargo xtask gate"));
        assert!(is("/x/cargo +stable xtask gate --failed"));
        assert!(!is("just check-docs"));
        assert!(!is("tools/scripts/dev/stilra-dev health"));
        assert!(!is("cargo xtask docs"));
        assert!(!is("cargo check gate"));
        assert!(!is("echo xtask gate"));
        assert!(!is("echo just gate"));
        assert!(is("env MODE=ci just gate"));
    }
}
