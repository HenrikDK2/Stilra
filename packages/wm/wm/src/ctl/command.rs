//! The line protocol: one request line, one reply, then the peer closes.
//!
//! Request: `hdr on|off|toggle|status [OUTPUT] [--persist]`.
//! Reply: `ok <text>` or `err <text>`; the text may span lines.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    On,
    Off,
    Toggle,
    Status,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HdrCommand {
    pub action: Action,
    pub output: Option<String>,
    /// Also write `hdr = yes|no` into the user config.
    pub persist: bool,
}

pub(crate) const USAGE: &str = "usage: hdr on|off|toggle|status [OUTPUT] [--persist]";

pub(crate) fn parse(line: &str) -> Result<HdrCommand, String> {
    let mut words = line.split_whitespace();

    if words.next() != Some("hdr") {
        return Err(USAGE.into());
    }

    let action = match words.next() {
        Some("on") => Action::On,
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
        return Err("--persist needs on, off or toggle".into());
    }

    Ok(HdrCommand {
        action,
        output,
        persist,
    })
}
