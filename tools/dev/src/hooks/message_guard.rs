//! Advisory message budget: necessary coordination must not be refused.

use super::io::{Out, briefed, context, cwd, tool_text};
use crate::common::json::Json;

const TARGET: usize = 600;

pub fn hook(event: &Json) -> Out {
    let size = tool_text(event, "message").len();

    if size <= TARGET || !briefed(&cwd(event)) {
        return Out::Pass;
    }

    context(
        "PreToolUse",
        &format!("Message is {size} B; aim for {TARGET} B, but retain necessary evidence."),
    )
}
