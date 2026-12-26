//! Which name a device shows, and where it came from, best source first:
//! the user's nickname, the administrator's directory, a name the machine
//! announces on the network, then a shortened node ID.
use stilra_announce::invisible;
pub use stilra_announce::{MAX_CHARS, Via, clean};

/// Declared worst to best, so a higher source always wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    #[default]
    Id,
    Announced(Via),
    Directory,
    Nickname,
}

impl Source {
    /// The quiet label shown after a name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => "ID",
            Self::Announced(Via::NetBios) => "NetBIOS",
            Self::Announced(Via::Service | Via::Mdns) => "Bonjour",
            Self::Announced(Via::Llmnr) => "LLMNR",
            Self::Directory => "Directory",
            Self::Nickname => "Nickname",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub source: Source,
}

/// First six hex digits, enough to tell a few devices apart.
pub fn short_id(id: &str) -> String {
    id.chars().take(6).collect()
}

/// What an edit field keeps while the user types or pastes: hidden and control
/// characters are dropped and the length is capped, so a finished entry is
/// almost always valid. Leading space is kept so typing a space never jumps.
pub fn typed(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !invisible(*ch))
        .take(MAX_CHARS)
        .collect()
}

/// Whether one more typed character fits the field.
pub fn accepts(ch: char, length: usize) -> bool {
    length < MAX_CHARS && !invisible(ch)
}

/// Pick the best usable name; unusable candidates are skipped, not shown.
pub fn resolve(
    id: &str,
    nickname: Option<&str>,
    directory: Option<&str>,
    announced: Option<(&str, Via)>,
) -> Name {
    let candidates = [
        nickname.map(|text| (text, Source::Nickname)),
        directory.map(|text| (text, Source::Directory)),
        announced.map(|(text, via)| (text, Source::Announced(via))),
    ];
    candidates
        .into_iter()
        .flatten()
        .find_map(|(text, source)| {
            Some(Name {
                text: clean(text)?,
                source,
            })
        })
        .unwrap_or_else(|| Name {
            text: short_id(id),
            source: Source::Id,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "1234abcdef";

    #[test]
    fn nickname_beats_directory_beats_announced_beats_id() {
        let all = |nick, dir, ann| resolve(ID, nick, dir, ann);
        let announced = Some(("pc-3", Via::NetBios));
        assert_eq!(
            all(Some("Mum"), Some("Laptop"), announced).source,
            Source::Nickname
        );
        assert_eq!(all(Some("Mum"), Some("Laptop"), announced).text, "Mum");
        assert_eq!(
            all(None, Some("Laptop"), announced).source,
            Source::Directory
        );
        assert_eq!(
            all(None, None, announced).source,
            Source::Announced(Via::NetBios)
        );
        let id = all(None, None, None);
        assert_eq!((id.text.as_str(), id.source), ("1234ab", Source::Id));
    }

    #[test]
    fn an_empty_or_invalid_nickname_reverts_to_the_discovered_name() {
        for bad in [
            "",
            "   ",
            "a\u{0}b",
            "x\u{202e}y",
            "tab\there",
            &"n".repeat(MAX_CHARS + 1),
        ] {
            let name = resolve(ID, Some(bad), Some("Laptop"), None);
            assert_eq!(
                (name.text.as_str(), name.source),
                ("Laptop", Source::Directory),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn hostile_announcements_fall_through_to_the_next_source() {
        let name = resolve(ID, None, None, Some(("evil\u{200b}name", Via::Mdns)));
        assert_eq!(name.source, Source::Id);
    }

    #[test]
    fn typing_drops_hidden_characters_and_stops_at_the_cap() {
        assert_eq!(typed("Mum\u{200b}'s\tPC\n"), "Mum'sPC");
        assert_eq!(
            typed(&"é".repeat(MAX_CHARS + 20)).chars().count(),
            MAX_CHARS
        );
        assert_eq!(typed("  keep  "), "  keep  ");
        assert!(accepts('a', MAX_CHARS - 1) && !accepts('a', MAX_CHARS));
        assert!(!accepts('\u{202e}', 0) && !accepts('\n', 0));
        // Whatever is typed is accepted by the store unless it is blank.
        assert!(clean(&typed("x\u{7}y\u{2066}z")).is_some());
    }

    #[test]
    fn individual_keys_and_paste_have_the_same_policy() {
        let raw = " \u{200b}é\n猫\u{202e}".repeat(MAX_CHARS);
        let mut keys = String::new();
        for ch in raw.chars() {
            if accepts(ch, keys.chars().count()) {
                keys.push(ch);
            }
        }

        assert_eq!(keys, typed(&raw));
        assert_eq!(keys.chars().count(), MAX_CHARS);
    }

    #[test]
    fn source_order_is_the_documented_priority() {
        assert!(Source::Nickname > Source::Directory);
        assert!(Source::Directory > Source::Announced(Via::Llmnr));
        assert!(Source::Announced(Via::Service) > Source::Id);
    }
}
