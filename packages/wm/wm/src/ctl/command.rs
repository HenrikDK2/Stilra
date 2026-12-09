//! The line protocol: one request line, one reply, then the peer closes.
//!
//! Request: `hdr on|auto|off|toggle|status [OUTPUT] [--persist]`.
//! Reply: `ok <text>` or `err <text>`; the text may span lines.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    On,
    /// HDR signalling only while HDR content is visible.
    Auto,
    Off,
    Toggle,
    Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HdrCommand {
    pub action: Action,
    pub output: Option<String>,
    /// Also write `hdr = on|auto|off` into the user config.
    pub persist: bool,
}

pub(crate) const USAGE: &str = "usage: hdr on|auto|off|toggle|status [OUTPUT] [--persist]";

pub(crate) fn parse(line: &str) -> Result<HdrCommand, String> {
    let mut words = line.split_whitespace();

    if words.next() != Some("hdr") {
        return Err(USAGE.into());
    }

    let action = match words.next() {
        Some("on") => Action::On,
        Some("auto") => Action::Auto,
        Some("off") => Action::Off,
        Some("toggle") => Action::Toggle,
        Some("status") => Action::Status,
        _ => return Err(USAGE.into()),
    };

    let mut output = None;
    let mut persist = false;

    for word in words {
        if word == "--persist" {
            persist = true;
        } else if word.starts_with('-') || output.replace(word.to_owned()).is_some() {
            return Err(USAGE.into());
        }
    }

    if persist && action == Action::Status {
        return Err("--persist needs on, auto, off or toggle".into());
    }

    Ok(HdrCommand {
        action,
        output,
        persist,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_take_an_output_and_persist() {
        for (word, action) in [
            ("on", Action::On),
            ("auto", Action::Auto),
            ("off", Action::Off),
        ] {
            let command = parse(&format!("hdr {word} DP-1 --persist")).unwrap();

            assert_eq!(command.action, action);
            assert_eq!(command.output.as_deref(), Some("DP-1"));
            assert!(command.persist);
        }

        assert!(parse("hdr automatic").is_err());
        assert!(parse("hdr auto A B").is_err());
    }

    #[test]
    fn removed_tools_are_usage_errors() {
        for line in [
            "hdr report",
            "hdr white 300",
            "hdr gamut srgb",
            "hdr metadata none",
            "hdr ab",
            "hdr compare",
            "hdr status --verbose",
        ] {
            assert_eq!(parse(line), Err(USAGE.to_owned()), "{line}");
        }
    }
}
