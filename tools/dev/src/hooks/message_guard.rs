//! Refuse worker messages to the lead over 600 bytes (worker.md Cloud worker).
//!
//! Only briefed workers (a `.target/worker/brief` file at the repository root) are limited; the
//! lead writes to the owner and workers freely. The report belongs in the handoff commit body.

use super::io::{Out, briefed, cwd, deny, tool_text};
use crate::common::json::Json;

const LIMIT: usize = 600;

pub fn hook(event: &Json) -> Out {
    let size = tool_text(event, "message").len();

    if size <= LIMIT || !briefed(&cwd(event)) {
        return Out::Pass;
    }

    deny(&format!(
        "Message is {size} B; workers send ≤{LIMIT} B (outcome, sha, decisions). \
         Put the report in the handoff commit body."
    ))
}
