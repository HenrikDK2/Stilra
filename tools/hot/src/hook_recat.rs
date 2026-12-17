//! A repeated Bash `cat FILES` of unchanged files becomes a short notice, like a repeated Read:
//! the identical repeat right after the notice passes. State is shared with `hook_token`.

use super::hook_cat::{parse_cat, split_cd};
use super::hook_fix::updated;
use super::hook_io::{Outcome, cwd_of};
use super::hook_token::{is_instruction, now, stamp, whole_key};
use super::hook_token_state::State;
use crate::common::json::Json;
use crate::common::{repo, shlex};
use std::path::PathBuf;

/// The notice rewrite when every file was already cat or read whole and is unchanged; otherwise
/// the files are recorded as read and the call passes.
pub fn fix_repeat_cat(data: &Json, state: &mut State) -> Option<Outcome> {
    let input = data.get("tool_input");
    let command = input.get("command").as_str()?;
    let split = split_cd(command, &cwd_of(data));
    let cat = parse_cat(&split.rest)?;

    if !cat.flags.is_empty() || split.rest.contains('|') {
        return None;
    }

    let paths: Vec<PathBuf> = cat
        .files
        .iter()
        .map(|f| repo::normalize(&split.cwd.join(f)))
        .collect();

    if paths.iter().any(|p| !p.is_file() || is_instruction(p)) {
        return None;
    }

    let seen: Vec<Option<(String, String)>> = paths
        .iter()
        .map(|p| state.reads.get(&whole_key(p)).cloned())
        .collect();
    let same = seen
        .iter()
        .zip(&paths)
        .all(|(s, p)| s.as_ref().is_some_and(|s| Some(&s.0) == stamp(p).as_ref()));
    let ident = paths
        .iter()
        .map(|p| p.to_string_lossy())
        .collect::<Vec<_>>()
        .join("|");

    if same && state.refuse_once(&format!("recat:{ident}"), false) {
        let at = seen[0].as_ref().map_or("", |s| s.1.as_str());
        let note = format!(
            "{} unchanged since it was read at {at}; its content is already in your context. \
Need a part: Read with offset/limit or the Grep tool. Need it again: repeat the same command once.",
            cat.files.join(" ")
        );
        let echo = format!(
            "{}echo {}",
            split.prefix,
            shlex::quote(&format!("[hook] {note}"))
        );

        return Some(updated(
            input,
            vec![("command", Json::Str(echo))],
            "repeat cat of unchanged files replaced by a notice.",
        ));
    }

    for path in &paths {
        if let Some(stamp) = stamp(path) {
            state.reads.insert(whole_key(path), (stamp, now()));
        }
    }

    None
}
