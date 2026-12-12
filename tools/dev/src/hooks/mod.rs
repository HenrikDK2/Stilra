//! Part D: agent hooks, `stilra-dev hook <name>`. Each hook reads the harness event (JSON) on
//! stdin and answers with the same stdout JSON, stderr text and exit code as the Python hook it
//! replaced. `scripts/hooks/run.sh` is the launcher the Claude and Codex configs call.

mod digest;
mod digest_kinds;
mod digest_shape;
mod digest_triggers;
mod handoff;
mod io;
mod message_guard;
mod push_guard;
mod session_guard;
mod stop_guards;
mod token;
mod token_common;
mod token_git;
mod token_read;

#[cfg(test)]
mod tests_engine;

use crate::Command;
use crate::common::json::Json;
use io::Out;
use std::io::Read;
use std::process::ExitCode;

pub const COMMANDS: &[Command] = &[Command {
    name: "hook",
    help: "hook NAME: run one agent hook (event JSON on stdin)",
    run,
}];

type Hook = fn(&Json) -> Out;

const HOOKS: &[(&str, Hook)] = &[
    ("token-guard", token::hook),
    // Compatibility for sessions with old hook configs; scripted edits are allowed.
    ("no-heredoc-patch", |_| Out::Pass),
    ("integration-push-guard", push_guard::hook),
    ("message-size-guard", message_guard::hook),
    ("session-revision-guard", session_guard::hook),
    ("result-digest", digest::hook),
    ("lead-merge-check", handoff::merge_check),
    ("lead-stop-guard", stop_guards::lead),
    ("worker-stop-guard", stop_guards::worker),
    ("compact-focus", handoff::compact_focus),
    ("reload-instructions", handoff::reload),
    ("role-prompt", handoff::prompt),
    ("role-guard", handoff::guard),
];

fn run(args: &[String]) -> ExitCode {
    let Some((_, hook)) = HOOKS
        .iter()
        .find(|(name, _)| args.first().is_some_and(|a| a == name))
    else {
        let names: Vec<&str> = HOOKS.iter().map(|(name, _)| *name).collect();
        eprintln!("usage: stilra-dev hook <{}>", names.join("|"));

        return ExitCode::from(2);
    };
    let mut input = String::new();
    let read = std::io::stdin().read_to_string(&mut input);
    let fail_open = args[0] == "result-digest";
    let required = matches!(
        args[0].as_str(),
        "role-prompt" | "role-guard" | "reload-instructions"
    );

    let event = match (read, Json::parse(&input)) {
        (Ok(_), Ok(event)) => event,
        _ if fail_open => return ExitCode::SUCCESS,
        _ => {
            eprintln!("hook {}: stdin is not a JSON event", args[0]);

            return if required {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            };
        }
    };

    emit(execute(*hook, event, required))
}

/// Run on a big stack: the regex matcher recurses once per repeated character.
fn execute(hook: fn(&Json) -> Out, event: Json, required: bool) -> Out {
    std::thread::Builder::new()
        .stack_size(512 << 20)
        .spawn(move || hook(&event))
        .ok()
        .and_then(|handle| handle.join().ok())
        .unwrap_or_else(|| {
            if required {
                Out::Block("Required role loader failed; repair it before proceeding.".into())
            } else {
                Out::Pass
            }
        })
}

fn emit(out: Out) -> ExitCode {
    match out {
        Out::Pass => ExitCode::SUCCESS,
        Out::Print(text) => {
            println!("{text}");

            ExitCode::SUCCESS
        }
        Out::Block(text) => {
            eprintln!("{text}");

            ExitCode::from(2)
        }
    }
}
