//! Which command is being run, found anywhere in it so wrappers like `nix develop -c` work.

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
    /// `grep` or `rg` as the program.
    Grep,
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
    args.iter().enumerate().any(|(at, arg)| {
        let program = Path::new(arg).file_name().and_then(|n| n.to_str());
        match program {
            Some("stilra-dev" | "just") => {
                subcommand(args, at + 1).is_some_and(|(_, g)| g == "gate")
            }
            Some("cargo") => subcommand(args, at + 1).is_some_and(|(xtask, name)| {
                name == "xtask" && subcommand(args, xtask + 1).is_some_and(|(_, g)| g == "gate")
            }),
            _ => false,
        }
    })
}

pub fn detect(args: &[String]) -> Kind {
    for (at, arg) in args.iter().enumerate() {
        let program = Path::new(arg).file_name().and_then(|n| n.to_str());
        let found = subcommand(args, at + 1);
        let kind = match (program, found) {
            (Some("cargo"), Some((_, "check" | "c" | "clippy" | "build" | "b"))) => Kind::Build,
            (Some("cargo"), Some((_, "nextest" | "test" | "t"))) => Kind::Test,
            (Some("git"), Some((diff, "diff"))) => Kind::Diff(diff),
            (Some("git"), Some((at, "status" | "log" | "show"))) => Kind::Git(at),
            (Some("grep" | "rg"), _) if at == 0 => Kind::Grep,
            (Some("cargo"), Some((_, "fmt"))) if !args.iter().any(|a| a == "--check") => Kind::Fmt,
            _ => continue,
        };
        return kind;
    }
    Kind::Other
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
        assert_eq!(of("rg -n x src"), Kind::Grep);
        assert_eq!(of("echo grep"), Kind::Other);
        assert_eq!(of("cargo fmt"), Kind::Fmt);
        assert_eq!(of("cargo fmt -- --check"), Kind::Other);
        assert_eq!(of("git branch"), Kind::Other);
        assert_eq!(of("cargo xtask gate"), Kind::Other);
        assert_eq!(of("echo cargo"), Kind::Other);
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
    }
}
