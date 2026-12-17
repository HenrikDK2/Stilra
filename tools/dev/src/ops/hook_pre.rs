//! `hook-pre`: one PreToolUse process per tool call, running the Bash rules, then the token
//! rules. The first block wins; otherwise the Bash rewrite (if any) is returned.

use super::hook_bash;
use super::hook_io::{Outcome, serve};
use super::hook_token;
use std::path::Path;
use std::process::ExitCode;

/// The combined response for one stdin document.
pub fn respond(input: &str, in_dev_env: bool, root: &Path) -> Outcome {
    let bash = hook_bash::respond(input, in_dev_env);

    if bash.code != 0 {
        return bash;
    }

    let token = hook_token::respond(input, root);

    if token.code != 0 || !token.out.is_empty() {
        token
    } else {
        bash
    }
}

pub fn run(_args: &[String]) -> ExitCode {
    let in_dev_env = std::env::var_os("STILRA_DEV_ENV").is_some_and(|v| !v.is_empty());

    serve(|input| respond(input, in_dev_env, &std::env::temp_dir()))
}
