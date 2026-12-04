//! Wallpaper block, converted into command-line arguments for the wallpaper process.

use super::*;

const FIELDS: [&str; 7] = [
    "path",
    "mode",
    "color",
    "interval",
    "order",
    "transition",
    "duration",
];

const PATH_EXAMPLE: &str = "path = ~/Pictures/wallpapers";

pub(super) fn setting(key: Word, errors: &mut Vec<Diagnostic>) {
    if !FIELDS.contains(&key.text) {
        errors.push(key.unknown(SETTING, &FIELDS));
    }
}

/// Validates the block and returns wallpaper arguments, one `--<key> <value>` pair per setting.
pub(super) fn parse(block: Block<'_>, errors: &mut Vec<Diagnostic>) -> Option<Vec<String>> {
    if !block.fields.contains_key("path") {
        let mut diagnostic = block.label.error("Wallpaper needs a path.", PATH_EXAMPLE);
        diagnostic.suggestion = Some(PATH_EXAMPLE.into());
        errors.push(diagnostic);
    }

    let mut args = Vec::new();

    for (key, value) in block.fields {
        let choices: &[&str] = match key {
            "mode" => &["fill", "fit", "stretch", "center", "tile", "solid"],
            "order" => &["random", "sorted"],
            "transition" => &["none", "fade", "slide", "wipe"],
            "color" => {
                if let Err(problem) = value.color("wallpaper", Alpha::Never) {
                    errors.push(problem);
                }

                &[]
            }
            "duration" | "interval" => {
                check_time(key, value, errors);
                &[]
            }
            "path" => &[],
            _ => continue,
        };

        if !choices.is_empty() && !choices.contains(&value.text) {
            errors.push(value.unknown(&format!("a wallpaper {key}"), choices));
        }

        if key == "path" {
            args.push("--image".into());
            args.push(expand_home(value.text));
        } else {
            args.push(format!("--{key}"));
            args.push(value.text.to_owned());
        }
    }

    Some(args)
}

/// Requires a time with a unit; a zero interval is rejected.
fn check_time(key: &str, value: Word, errors: &mut Vec<Diagnostic>) {
    let mut rule = DurationRule::new(Units::LONG).label("wallpaper time");

    if key == "interval" {
        rule = rule.positive();
    }

    if let Err(problem) = value.duration(&rule) {
        errors.push(problem);
    }
}

/// Expands a leading `~` to `$HOME`; the path stays unchanged when `HOME` is unset.
fn expand_home(path: &str) -> String {
    let expanded = (path == "~" || path.starts_with("~/"))
        .then(|| std::env::var("HOME").ok())
        .flatten()
        .map(|home| format!("{home}{}", &path[1..]));
    expanded.unwrap_or_else(|| path.to_owned())
}
