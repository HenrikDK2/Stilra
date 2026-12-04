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

/// Units accepted for slideshow interval and transition duration.
const TIME_UNITS: [(&str, u64); 4] = [
    ("ms", NANOS_PER_MILLISECOND),
    ("s", NANOS_PER_SECOND),
    ("m", NANOS_PER_MINUTE),
    ("h", NANOS_PER_HOUR),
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
                check_color(value, errors);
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

/// Requires `#rrggbb`, suggesting a fix for a missing `#` or `#rgb` shorthand.
fn check_color(value: Word, errors: &mut Vec<Diagnostic>) {
    let text = value.text;
    let valid = text.len() == 7
        && text.starts_with('#')
        && text[1..].bytes().all(|byte| byte.is_ascii_hexdigit());
    if valid {
        return;
    }

    let mut diagnostic = value.error("Invalid wallpaper color.", "#rrggbb");
    let digits = text.trim_start_matches('#');

    if digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        diagnostic.suggestion = match digits.len() {
            6 => Some(format!("#{digits}")),
            3 => {
                let doubled: String = digits.chars().flat_map(|digit| [digit, digit]).collect();
                Some(format!("#{doubled}"))
            }
            _ => None,
        };
    }

    errors.push(diagnostic);
}

/// Requires a time with a unit; a zero interval is rejected. A bare number gets an
/// `ms` suggestion when that would be valid.
fn check_time(key: &str, value: Word, errors: &mut Vec<Diagnostic>) {
    let text = value.text;
    let nanos = duration_nanos(text, &TIME_UNITS);

    if nanos.is_some() && !(key == "interval" && nanos == Some(0)) {
        return;
    }

    let mut diagnostic = value.error("Invalid wallpaper time.", "600ms, 30s, 10m, or 1h");
    let fits_as_milliseconds = text.parse::<u64>().is_ok_and(|number| {
        number <= u64::MAX / NANOS_PER_MILLISECOND && (number > 0 || key == "duration")
    });

    if fits_as_milliseconds {
        diagnostic.suggestion = Some(format!("{text}ms"));
    }

    errors.push(diagnostic);
}

/// Expands a leading `~` to `$HOME`; the path stays unchanged when `HOME` is unset.
fn expand_home(path: &str) -> String {
    let expanded = (path == "~" || path.starts_with("~/"))
        .then(|| std::env::var("HOME").ok())
        .flatten()
        .map(|home| format!("{home}{}", &path[1..]));
    expanded.unwrap_or_else(|| path.to_owned())
}
