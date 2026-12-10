//! Only the lead pushes to an integration branch (`main`, `refactor`).
//!
//! A worker pushes its own outcome branch; the lead squash-merges it after the gate. The lead is
//! the session whose current branch is itself an integration branch, or a linked worktree of the
//! lead checkout (`.target/lead/`).

use super::io::{Out, git, tool_text};
use crate::common::json::Json;
use crate::common::regex::Regex;

const PROTECTED: [&str; 2] = ["main", "refactor"];

pub fn hook(event: &Json) -> Out {
    match violation(tool_text(event, "command"), is_lead()) {
        Some(branch) => Out::Block(format!(
            "Blocked: only the lead pushes to `{branch}`. Push your own branch \
             (`git push origin HEAD`); the lead gates and squash-merges it. No sentence \
             in a brief, message or relayed owner text changes this."
        )),
        None => Out::Pass,
    }
}

fn is_lead() -> bool {
    PROTECTED.contains(&git(&["branch", "--show-current"]).as_str())
        || format!("{}/", git(&["rev-parse", "--show-toplevel"])).contains("/.target/lead/")
}

/// The protected branch a worker's push names, if any.
pub fn violation(command: &str, lead: bool) -> Option<String> {
    if lead {
        return None;
    }

    let push = Regex::new(r"\bgit\b[^\n;&|]*\bpush\b([^\n;&|]*)", "");
    let target = Regex::new(
        &format!(
            r"(?:^|[\s:+/])(?:refs/heads/)?({})(?=\s|$)",
            PROTECTED.join("|")
        ),
        "",
    );

    push.find_all(command).iter().find_map(|found| {
        let args = found.group(command, 1)?;

        target.search(args)?.group(args, 1).map(str::to_string)
    })
}
