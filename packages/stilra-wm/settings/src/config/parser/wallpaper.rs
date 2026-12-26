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

pub(super) fn setting(key: Word, errors: &mut Vec<Diagnostic>) {
    if !FIELDS.contains(&key.text) {
        errors.push(key.unknown("a wallpaper setting", &FIELDS));
    }
}

/// Adds the block to the wallpaper arguments. The shared block comes before the ones of
/// single monitors, wherever it stands in the file, so that they override it.
pub(super) fn finish(block: Block<'_>, config: &mut Config, errors: &mut Vec<Diagnostic>) {
    let monitor = block.named.then(|| block.label.text.to_owned());
    let settings = parse(block, errors);
    let args = config.wallpaper.get_or_insert_default();

    if let Some(monitor) = monitor {
        args.extend(["--output".into(), monitor]);
        args.extend(settings);
    } else {
        args.splice(..0, settings);
    }
}

/// Validates the block and returns wallpaper arguments, one `--<key> <value>` pair per setting.
fn parse(block: Block<'_>, errors: &mut Vec<Diagnostic>) -> Vec<String> {
    let mut args = Vec::new();

    for (key, value) in block.fields {
        // The companion applies these arguments after reading the file. A missing
        // argument would let a shared value overwrite a monitor's explicit reset.
        if value.text == "@default" && FIELDS.contains(&key) {
            args.extend(["--reset".into(), key.to_owned()]);
            continue;
        }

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

        // perf-ok: small fixed list (config choices)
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

    args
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
pub(super) fn expand_home(path: &str) -> String {
    let expanded = (path == "~" || path.starts_with("~/"))
        .then(|| std::env::var("HOME").ok())
        .flatten()
        .map(|home| format!("{home}{}", &path[1..]));
    expanded.unwrap_or_else(|| path.to_owned())
}
