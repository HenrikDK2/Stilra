//! `stilra-dev tables keysyms|filename-fold`: regenerate checked-in lookup tables from data
//! files (`just tables`). Offline tools, never run by tests or builds.

mod fold;
mod keysyms;
mod unicode;

use crate::Command;
use std::process::ExitCode;
use stilra_tool_common::{Result, finish, repo};

pub const COMMANDS: &[Command] = &[Command {
    name: "tables",
    help: "regenerate checked-in lookup tables: keysyms | filename-fold [--check]",
    run,
}];

const USAGE: &str = concat!(
    "usage: stilra-dev tables keysyms [XKBCOMMON_SRC_DIR] [--check]\n",
    "       stilra-dev tables filename-fold [UCD_DIR] [--check]\n",
    "  defaults: $STILRA_XKBCOMMON_SRC, $STILRA_UCD (dev shell)"
);

fn run(args: &[String]) -> ExitCode {
    finish(body(args))
}

fn dir(rest: &[&str], variable: &str) -> Result<String> {
    rest.get(1)
        .map(|arg| (*arg).to_string())
        .or_else(|| std::env::var(variable).ok())
        .ok_or_else(|| USAGE.to_string())
}

fn arguments(args: &[String]) -> Result<(Vec<&str>, bool)> {
    let mut operands = Vec::new();
    let mut check = false;
    let mut positional = false;
    for arg in args.iter().map(String::as_str) {
        match arg {
            "--" if !positional => positional = true,
            "--check" if !positional => check = true,
            option if !positional && option.starts_with('-') => {
                return Err(format!("unknown option {option}\n{USAGE}"));
            }
            value => operands.push(value),
        }
    }

    if operands.len() > 2 {
        return Err(USAGE.into());
    }
    Ok((operands, check))
}

fn body(args: &[String]) -> Result<()> {
    let (rest, check) = arguments(args)?;
    match rest.first().copied() {
        Some("keysyms") => {
            let source = dir(&rest, "STILRA_XKBCOMMON_SRC")?;
            let header = format!("{source}/include/xkbcommon/xkbcommon-keysyms.h");
            let utf = format!("{source}/src/keysym-utf.c");
            write(
                "libs/platform/keymap/src/keysyms.txt",
                keysyms::generate(&header, &utf)?.into_bytes(),
                check,
            )
        }
        Some("filename-fold") => {
            let (bytes, summary) = fold::generate(&dir(&rest, "STILRA_UCD")?)?;
            eprintln!("{summary}");
            write("libs/platform/os/files/src/filename-fold.bin", bytes, check)
        }
        _ => Err(USAGE.into()),
    }
}

/// Write the table, or with `--check` fail when the checked-in file differs.
fn write(relative: &str, bytes: Vec<u8>, check: bool) -> Result<()> {
    let path = repo::root().join(relative);

    if check {
        let current = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;

        return if current == bytes {
            println!("{relative}: identical ({} bytes)", bytes.len());
            Ok(())
        } else {
            Err(format!("{relative}: differs from the generated table"))
        };
    }

    stilra_tool_common::persist::write(&path, &bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{relative}: wrote {} bytes", bytes.len());

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn misspelled_check_cannot_start_table_generation() {
        let wrong = ["filename-fold", "/data", "--chek"].map(String::from);
        assert!(arguments(&wrong).is_err());
        let check = ["filename-fold", "--check", "/data"].map(String::from);
        assert_eq!(
            arguments(&check).unwrap(),
            (vec!["filename-fold", "/data"], true)
        );
        let extras = ["filename-fold", "/data", "extra"].map(String::from);
        assert!(arguments(&extras).is_err());
    }
}
