//! The line protocol: one request line, one reply, then the peer closes.
//!
//! Request: `hdr on|auto|off|toggle|status [OUTPUT] [--persist]`, `hdr gamut native|srgb`,
//! or `hdr white NITS [OUTPUT] [--persist]`.
//! Reply: `ok <text>` or `err <text>`; the text may span lines.

use crate::backend::kms::plan::MetadataMode;
use std::ops::RangeInclusive;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    On,
    /// HDR signalling only while HDR content is visible.
    Auto,
    Off,
    Toggle,
    Status,
    /// Complete HDR diagnostics text.
    Report,
    /// Runtime SDR reference white in nits.
    White(u16),
    /// Runtime SDR gamut on HDR outputs.
    Gamut(wm_core::config::SdrGamut),
    /// Runtime InfoFrame static metadata variant.
    Metadata(MetadataMode),
}

/// Same range as the `reference-white` config key.
const WHITE_NITS: RangeInclusive<u16> = 80..=1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HdrCommand {
    pub action: Action,
    pub output: Option<String>,
    /// Also write `hdr = on|auto|off` (or `reference-white = NITS`) into the user config.
    pub persist: bool,
    /// `status --verbose`: EDID, gamut, metadata and signalling details.
    pub verbose: bool,
}

pub(crate) const USAGE: &str = "usage: hdr on|auto|off|toggle|status [OUTPUT] [--verbose] \
    [--persist] | hdr report [OUTPUT] | hdr white NITS [OUTPUT] [--persist] \
    | hdr gamut native|srgb [OUTPUT] [--persist] \
    | hdr metadata content|none|capped [OUTPUT]";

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
        Some("report") => Action::Report,
        Some("white") => match words.next().map(str::parse::<u16>) {
            Some(Ok(nits)) if WHITE_NITS.contains(&nits) => Action::White(nits),
            _ => {
                return Err(format!(
                    "white needs NITS from {} to {}",
                    WHITE_NITS.start(),
                    WHITE_NITS.end()
                ));
            }
        },
        Some("gamut") => match words.next() {
            Some("native") => Action::Gamut(wm_core::config::SdrGamut::Native),
            Some("srgb") => Action::Gamut(wm_core::config::SdrGamut::Srgb),
            _ => return Err("gamut needs native or srgb".into()),
        },
        Some("metadata") => match words.next() {
            Some("content") => Action::Metadata(MetadataMode::Content),
            Some("none") => Action::Metadata(MetadataMode::None),
            Some("capped") => Action::Metadata(MetadataMode::Capped),
            _ => return Err("metadata needs content, none or capped".into()),
        },
        _ => return Err(USAGE.into()),
    };

    let mut output = None;
    let mut persist = false;
    let mut verbose = false;

    for word in words {
        if word == "--persist" {
            persist = true;
        } else if word == "--verbose" && action == Action::Status {
            verbose = true;
        } else if word.starts_with('-') || output.replace(word.to_owned()).is_some() {
            return Err(USAGE.into());
        }
    }

    if persist
        && matches!(
            action,
            Action::Status | Action::Report | Action::Metadata(_)
        )
    {
        return Err("--persist needs on, auto, off, toggle, white or gamut".into());
    }

    Ok(HdrCommand {
        action,
        output,
        persist,
        verbose,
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
    fn metadata_takes_a_variant_and_an_output() {
        for (word, mode) in [
            ("content", MetadataMode::Content),
            ("none", MetadataMode::None),
            ("capped", MetadataMode::Capped),
        ] {
            let command = parse(&format!("hdr metadata {word} DP-1")).unwrap();

            assert_eq!(command.action, Action::Metadata(mode));
            assert_eq!(command.output.as_deref(), Some("DP-1"));
        }

        assert!(parse("hdr metadata").is_err());
        assert!(parse("hdr metadata loud").is_err());
        assert!(parse("hdr metadata none --persist").is_err());
    }
}
