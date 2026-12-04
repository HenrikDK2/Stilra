use super::*;

pub(super) fn setting(key: Word, errors: &mut Vec<Diagnostic>) {
    let fields = &[
        "path",
        "mode",
        "color",
        "interval",
        "order",
        "transition",
        "duration",
    ];
    if !fields.contains(&key.text) {
        errors.push(key.unknown(SETTING, fields));
    }
}

pub(super) fn parse(block: Block<'_>, errors: &mut Vec<Diagnostic>) -> Option<Vec<String>> {
    let mut args = Vec::new();
    if !block.fields.contains_key("path") {
        let example = "path = ~/Pictures/wallpapers";
        let mut diagnostic = block.label.error("Wallpaper needs a path.", example);
        diagnostic.suggestion = Some(example.into());
        errors.push(diagnostic);
    }
    for (key, value) in block.fields {
        let v = value.text;
        let choices: &[&str] = match key {
            "mode" => &["fill", "fit", "stretch", "center", "tile", "solid"],
            "order" => &["random", "sorted"],
            "transition" => &["none", "fade", "slide", "wipe"],
            "color" => {
                if !(v.len() == 7
                    && v.starts_with('#')
                    && v[1..].bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    let mut diagnostic = value.error("Invalid wallpaper color.", "#rrggbb");
                    let digits = v.trim_start_matches('#');
                    if digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                        diagnostic.suggestion = match digits.len() {
                            6 => Some(format!("#{digits}")),
                            3 => Some(format!(
                                "#{}",
                                digits.chars().flat_map(|c| [c, c]).collect::<String>()
                            )),
                            _ => None,
                        };
                    }
                    errors.push(diagnostic);
                }
                &[]
            }
            "duration" | "interval" => {
                let time = [
                    ("ms", 1_000_000),
                    ("s", 1_000_000_000),
                    ("m", 60_000_000_000),
                    ("h", 3_600_000_000_000),
                ]
                .into_iter()
                .find_map(|(unit, factor)| {
                    v.strip_suffix(unit)?
                        .parse::<u64>()
                        .ok()?
                        .checked_mul(factor)
                });
                if time.is_none() || (key == "interval" && time == Some(0)) {
                    let mut diagnostic =
                        value.error("Invalid wallpaper time.", "600ms, 30s, 10m, or 1h");
                    if v.parse::<u64>()
                        .is_ok_and(|n| n <= u64::MAX / 1_000_000 && (n > 0 || key == "duration"))
                    {
                        diagnostic.suggestion = Some(format!("{v}ms"));
                    }
                    errors.push(diagnostic);
                }
                &[]
            }
            "path" => &[],
            _ => continue,
        };
        if !choices.is_empty() && !choices.contains(&v) {
            errors.push(value.unknown(&format!("a wallpaper {key}"), choices));
        }
        args.push(if key == "path" {
            "--image".into()
        } else {
            format!("--{key}")
        });
        let expanded = (key == "path" && (v == "~" || v.starts_with("~/")))
            .then(|| std::env::var("HOME").ok())
            .flatten()
            .map(|home| format!("{home}{}", &v[1..]));
        args.push(expanded.unwrap_or_else(|| v.to_owned()));
    }
    Some(args)
}
