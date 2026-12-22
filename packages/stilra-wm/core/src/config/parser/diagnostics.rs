//! Messages for configuration problems; the diagnostic type itself lives in `stilra-config`.

use stilra_config::{Diagnostic, Word};

/// Reports a layout column width that is not a positive number or percentage.
pub(super) fn width_error(word: Word) -> Diagnostic {
    word.error(
        format!("'{}' is not a positive column width.", word.text),
        "a positive number such as 25 or 25%",
    )
}

/// Reports a block name already used by an earlier block of the same kind.
pub(super) fn duplicate_block(label: Word) -> Diagnostic {
    label.error(
        format!("'{}' is already defined.", label.text),
        "a unique block name",
    )
}

pub(super) const DUP_MOD: (&str, &str) = (
    "This modifier appears twice.",
    "each modifier once, followed by a key",
);
pub(super) const EMPTY_APP: (&str, &str) = (
    "This app has no settings.",
    "an app setting such as workspace = 1",
);
pub(super) const MISSING_COLUMNS: (&str, &str) =
    ("This layout needs column widths.", "columns = 50% 50%");
pub(super) const WORKSPACE: (&str, &str) =
    ("Choose a workspace from 1 to 10.", "a number from 1 to 10");
pub(super) const OWNED_WORKSPACES: (&str, &str) = (
    "Choose workspaces from 1 to 10.",
    "workspace numbers with spaces between, like 1 4 7",
);
pub(super) const DUP_WORKSPACE: (&str, &str) =
    ("This workspace appears twice.", "each workspace once");
pub(super) const DUP_BIND: (&str, &str) =
    ("This shortcut appears twice.", "one entry per shortcut");
pub(super) const STRAY_CLOSE: (&str, &str) =
    ("This '}' has no opening block.", "a setting or block");
pub(super) const UNCLOSED_BLOCK: (&str, &str) = (
    "This block is missing its closing '}'.",
    "'}' before the next block",
);
pub(super) const HEADER: (&str, &str) = (
    "Check the name before '{'.",
    concat!(
        "layout <name> {, app <app-id> {, keybinds {, gaps {, window {, output {, ",
        "output NAME {, output \"Make Model Serial\" {, ",
        "panel {, theme {, wallpaper {, wallpaper NAME {, animations {, idle {, screenshare {, ",
        "or exclude [preset] { inside screenshare",
    ),
);
pub(super) const NESTED_ONLY: (&str, &str) = (
    "Put exclude blocks inside screenshare { }.",
    "exclude { inside a screenshare block",
);
pub(super) const EXCLUDE_MATCH: (&str, &str) = (
    "This exclude rule needs one match key.",
    "app-id = ..., title = ... or layer = ...",
);
pub(super) const EXCLUDE_TWO_MATCHES: (&str, &str) = (
    "Use only one match key in each exclude block.",
    "one of app-id, title or layer",
);
pub(super) const PRESET_MATCH: (&str, &str) = (
    "A preset already chooses what to exclude.",
    "only mode = mask inside an exclude preset",
);
pub(super) const BLUR_APP_ID: (&str, &str) = ("Blur works only with app-id rules.", "mode = mask");
pub(super) const EXCLUDE_MODE: (&str, &str) = ("Choose mask or blur.", "mask or blur");
pub(super) const MATCH_WILDCARD: (&str, &str) = (
    "Put wildcards only at the ends of the value.",
    "a value such as org.keepassxc.* or *Private Browsing*",
);
pub(super) const WILDCARD: (&str, &str) = (
    "Put wildcards only at the ends of the app id.",
    "an app id such as *chat or chat*",
);
pub(super) const MISSING_EQUALS: (&str, &str) = (
    "This line needs '=' or an opening '{'.",
    "name = value or a block header ending in '{'",
);
pub(super) const MISSING_VALUE: (&str, &str) =
    ("Type a value after '='.", "a value on the same line");
pub(super) const DUP_SETTING: (&str, &str) =
    ("This setting appears twice.", "one entry for each setting");
pub(super) const UNCLOSED_EOF: (&str, &str) = (
    "This block is missing its closing '}'.",
    "'}' on its own line",
);
pub(super) const COMMAND_EXPECTED: &str = "a command with optional arguments";
pub(super) const EXTRA_ARGS: &str = "Remove the extra words after this action.";
pub(super) const NO_ARGS: &str = "This action takes no other words.";
pub(super) const MIDDLE: &str = "'middle' needs exactly three columns.";
pub(super) const KEY_NAME: &str = "a US key name or code<N> (evdev)";
pub(super) const KEY: &str = "a key name";
pub(super) const MODIFIER: &str = "a modifier";
pub(super) const COLUMN: &str = "a column in this layout";
pub(super) const EMPTY: &str = "an empty-column setting";
pub(super) const ACTION: &str = "an action";
pub(super) const DIRECTION: &str = "a direction";
pub(super) const CYCLE: &str = "a layout action";
pub(super) const SHARE: &str = "a share action";
pub(super) const SETTING: &str = "a top-level setting";
pub(super) const BLOCK: &str = "a block name";
pub(super) const PRESET: &str = "an exclude preset";
