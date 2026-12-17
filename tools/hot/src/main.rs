//! `stilra-hot`: dispatcher for the hot-path tools. Exit 2 with usage on an unknown command.

use std::process::ExitCode;

use stilra_hot::{COMMANDS, KEEP_CWD, common};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args
        .first()
        .is_some_and(|name| KEEP_CWD.contains(&name.as_str()))
    {
        let _ = std::env::set_current_dir(common::repo::root());
    }
    let Some((name, rest)) = args.split_first() else {
        return usage();
    };
    match COMMANDS.iter().find(|command| command.name == name) {
        Some(command) => (command.run)(rest),
        None => usage(),
    }
}

fn usage() -> ExitCode {
    eprintln!("usage: stilra-hot <command> [args]\n");
    for command in COMMANDS {
        eprintln!("  {:<14} {}", command.name, command.help);
    }
    ExitCode::from(2)
}
