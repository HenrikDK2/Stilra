//! Reader for the `wm` configuration syntax: lines of `key = value` settings and
//! `name {` blocks, with `#` comments. Positions survive every step, so a problem
//! is reported at the exact text that caused it.
//!
//! ```text
//! use stilra_config::{Line, Word, uncomment};
//!
//! let line = Line { number: 3, source: "font = \"Noto #1\"  # main font" };
//! let code = uncomment(line.source).trim();
//! assert_eq!(code, "font = \"Noto #1\"");
//!
//! let value = Word { line, text: &line.source[7..11] };
//! let problem = value.unknown("a font", &["Noto Sans"]);
//! assert_eq!((problem.line, problem.column), (3, 8));
//! ```

/// Native `initial-view` names in Task Manager toolbar order.
pub const TASK_MANAGER_VIEWS: &[&str] = &["all", "applications", "background", "system"];

mod args;
mod choice;
mod color;
mod diagnostic;
mod duration;
mod edit;
mod file;
mod lexer;
pub mod look;
mod managed;
mod monitors;
pub mod theme;
#[cfg(feature = "watch")]
mod watch;
mod word;

pub use args::{config_flag, yes_no};
pub use color::{Alpha, Color};
pub use diagnostic::{Diagnostic, parse_utf8};
pub use duration::{DurationError, DurationRule, Units, parse_nanos};
pub use edit::{EditError, set_block_settings};
pub use look::Look;
pub use monitors::MonitorChoice;
pub use theme::Theme;
mod command;
pub use command::command_words;
pub use file::{
    create_default, default_path, default_source, edit_file, edit_outputs, edit_path, ensure_block,
    load_block, read_bytes, read_to_string, read_user_config,
};

pub use lexer::{
    block_header, block_settings, first_word, monitor_block_settings, monitor_header, uncomment,
    uncomment_color_value, visit_entries,
};
#[cfg(feature = "watch")]
pub use watch::WatchedConfig;
pub use word::{Line, Word};
