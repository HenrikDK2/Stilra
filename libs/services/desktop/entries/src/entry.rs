//! One parsed `.desktop` file.

use super::{
    Locale,
    ini::{self, Section},
};

use std::path::{Path, PathBuf};

/// An application described by a `.desktop` file.
///
/// ```text
/// use stilra_desktop_entries::{DesktopEntry, Locale};
///
/// let text = "[Desktop Entry]\nType=Application\nName=Editor\nName[de]=Bearbeiter\n\
///             Exec=editor --new-window %F\nStartupWMClass=editor-main\n";
/// let entry = DesktopEntry::parse("editor", text, &Locale::parse("de_DE.UTF-8")).unwrap();
///
/// assert_eq!(entry.name, "Bearbeiter");
/// assert_eq!(entry.startup_wm_class.as_deref(), Some("editor-main"));
/// assert_eq!(
///     entry.command(&["/tmp/a b.txt"]).unwrap(),
///     ["editor", "--new-window", "/tmp/a b.txt"]
/// );
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    /// Desktop file ID without `.desktop`, with installed subdirectories joined by hyphens.
    pub id: String,
    /// Where the entry was read from; empty for [`DesktopEntry::parse`].
    pub path: PathBuf,
    /// Localized `Name`, or the ID when the file has none.
    pub name: String,
    /// Localized `GenericName` and bounded `Keywords`, boxed to keep `DesktopEntry` compact.
    pub search_terms: Option<Box<(Option<String>, Vec<String>)>>,
    /// `Icon`: a theme icon name or an absolute path.
    pub icon: Option<String>,
    /// Raw `Exec` line; [`DesktopEntry::command`] expands it.
    pub exec: Option<String>,
    /// Optional executable required by the desktop entry.
    pub try_exec: Option<String>,
    /// Hidden from menus by `NoDisplay` or desktop restrictions, still a valid icon source.
    pub no_display: bool,
    /// `Hidden`: the entry counts as deleted.
    pub hidden: bool,
    /// `Terminal`: the program wants a terminal window.
    pub terminal: bool,
    /// Desktop names advertised by a display-manager session.
    pub desktop_names: Vec<String>,
    /// `StartupWMClass`: the window class or app ID the program's windows use.
    pub startup_wm_class: Option<String>,
    /// Original desktop file ID of a local launcher copied by the dock.
    pub pin_source_id: Option<Box<str>>,
    /// `MimeType` values the program opens.
    pub mime_types: Vec<String>,
    /// `Categories` values, such as `TextEditor`.
    pub categories: Vec<String>,
}

const MAX_KEYWORDS: usize = 32;
const MAX_KEYWORD_BYTES: usize = 128;

/// `Categories` of programs that play or record. Main categories are left out where most of
/// their programs are silent, such as `Network` and `Utility`.
const SOUND_CATEGORIES: &[&str] = &[
    "AudioVideo",
    "Audio",
    "Video",
    "Player",
    "Music",
    "TV",
    "Game",
    "WebBrowser",
    "InstantMessaging",
    "Chat",
    "IRCClient",
    "Telephony",
    "VideoConference",
];

impl DesktopEntry {
    fn has_category(&self, wanted: &[&str]) -> bool {
        // perf-ok: both lists hold some fixed words
        self.categories
            .iter()
            .any(|category| wanted.contains(&category.as_str()))
    }

    /// Whether the entry's categories promise sound: players, games, browsers, chat and calls.
    ///
    /// ```
    /// use stilra_desktop_entries::{DesktopEntry, Locale};
    /// let text = "[Desktop Entry]\nName=Player\nCategories=AudioVideo;";
    /// let entry = DesktopEntry::parse("player", text, &Locale::default()).unwrap();
    /// assert!(entry.plays_sound());
    /// ```
    pub fn plays_sound(&self) -> bool {
        self.has_category(SOUND_CATEGORIES)
    }

    /// Whether other programs run inside its windows.
    pub fn is_terminal_emulator(&self) -> bool {
        self.has_category(&["TerminalEmulator"])
    }

    /// Localized `GenericName`, such as `Web Browser`.
    pub fn generic_name(&self) -> Option<&str> {
        self.search_terms.as_deref()?.0.as_deref()
    }

    /// Localized `Keywords` values, semicolon-separated and bounded.
    pub fn keywords(&self) -> &[String] {
        self.search_terms
            .as_deref()
            .map_or(&[], |(_, keywords)| keywords.as_slice())
    }

    /// Attach `GenericName` and `Keywords` search terms cleanly without allocating when empty.
    pub fn with_search_terms(
        mut self,
        generic_name: Option<String>,
        keywords: Vec<String>,
    ) -> Self {
        self.search_terms = pack_search_terms(generic_name, keywords);
        self
    }

    /// Reads and parses the file at `path`; the ID is its name without `.desktop`.
    pub fn load(path: &Path, locale: &Locale) -> Option<Self> {
        let id = path.file_name()?.to_str()?.strip_suffix(".desktop")?;
        Self::load_as(path, id, locale)
    }

    pub(crate) fn load_as(path: &Path, id: &str, locale: &Locale) -> Option<Self> {
        let bytes = stilra_sys::fs::read_regular_limited(path, 1 << 20).ok()?;
        let mut entry = Self::parse(id, std::str::from_utf8(&bytes).ok()?, locale)?;
        entry.path = path.to_path_buf();

        Some(entry)
    }

    /// Parses file `text`.
    ///
    /// `None` without a `[Desktop Entry]` group or when its `Type` is not `Application`.
    pub fn parse(id: &str, text: &str, locale: &Locale) -> Option<Self> {
        let tags = locale.candidates();
        let group = ini::parse_group(text, "Desktop Entry", |key| wanted_key(key, &tags))?;
        Self::from_group(id, &group, locale)
    }

    /// Parse an explicitly opened application, including its working directory.
    /// Unlike legacy menu entries, files offered for execution must declare their type.
    pub fn parse_launcher(
        path: &Path,
        text: &str,
        locale: &Locale,
    ) -> Option<(Self, Option<PathBuf>)> {
        let id = path.file_name()?.to_str()?.strip_suffix(".desktop")?;
        let tags = locale.candidates();
        let group = ini::parse_group(text, "Desktop Entry", |key| {
            key == "Path" || wanted_key(key, &tags)
        })?;
        if group.get("Type") != Some("Application") {
            return None;
        }
        let mut entry = Self::from_group(id, &group, locale)?;
        entry.path = path.to_owned();
        let directory = group
            .get("Path")
            .map(ini::unescape)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute());
        Some((entry, directory))
    }

    fn from_group(id: &str, group: &Section, locale: &Locale) -> Option<Self> {
        if group.get("Type").is_some_and(|kind| kind != "Application") {
            return None;
        }

        let string = |key: &str| group.get(key).map(ini::unescape).filter(|v| !v.is_empty());

        let generic_name = localized_string(group, "GenericName", locale);
        let keywords = group
            .get_localized("Keywords", locale)
            .map(parse_keywords)
            .unwrap_or_default();

        Some(Self {
            id: id.to_owned(),
            path: PathBuf::new(),
            name: localized_string(group, "Name", locale).unwrap_or_else(|| id.to_owned()),
            search_terms: pack_search_terms(generic_name, keywords),
            icon: string("Icon"),
            exec: string("Exec"),
            try_exec: string("TryExec"),
            no_display: flag(group, "NoDisplay")
                || !shown_on(
                    &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
                    group.get("OnlyShowIn"),
                    group.get("NotShowIn"),
                ),
            hidden: flag(group, "Hidden"),
            terminal: flag(group, "Terminal"),
            desktop_names: group
                .get("DesktopNames")
                .map(ini::semicolon_list)
                .unwrap_or_default(),
            startup_wm_class: string("StartupWMClass"),
            pin_source_id: string("X-Stilra-SourceId").map(String::into_boxed_str),
            mime_types: group
                .get("MimeType")
                .map(ini::semicolon_list)
                .unwrap_or_default(),
            categories: group
                .get("Categories")
                .map(ini::semicolon_list)
                .unwrap_or_default(),
        })
    }

    /// Whether menus and launchers list the entry.
    pub fn is_visible(&self) -> bool {
        !self.no_display && !self.hidden
    }
}

fn shown_on(current: &str, only: Option<&str>, excluded: Option<&str>) -> bool {
    for desktop in current.split(':').filter(|desktop| !desktop.is_empty()) {
        if only.is_some_and(|list| list.split(';').any(|id| id == desktop)) {
            return true;
        }
        if excluded.is_some_and(|list| list.split(';').any(|id| id == desktop)) {
            return false;
        }
    }
    only.is_none()
}

/// Keys of the entry group the parser reads; localized keys only for the locale's tags.
fn wanted_key(key: &str, tags: &[String]) -> bool {
    match key.split_once('[') {
        Some(("Name" | "GenericName" | "Keywords", tag)) => tag
            .strip_suffix(']')
            .is_some_and(|tag| tags.iter().any(|candidate| candidate == tag)),
        Some(_) => false,
        None => matches!(
            key,
            "Type"
                | "Name"
                | "GenericName"
                | "Keywords"
                | "Icon"
                | "Exec"
                | "TryExec"
                | "NoDisplay"
                | "OnlyShowIn"
                | "NotShowIn"
                | "Hidden"
                | "Terminal"
                | "DesktopNames"
                | "StartupWMClass"
                | "X-Stilra-SourceId"
                | "MimeType"
                | "Categories"
        ),
    }
}

fn pack_search_terms(
    generic_name: Option<String>,
    keywords: Vec<String>,
) -> Option<Box<(Option<String>, Vec<String>)>> {
    if generic_name.is_none() && keywords.is_empty() {
        None
    } else {
        Some(Box::new((generic_name, keywords)))
    }
}

fn localized_string(group: &Section, key: &str, locale: &Locale) -> Option<String> {
    group
        .get_localized(key, locale)
        .map(ini::unescape)
        .filter(|value| !value.is_empty())
}

fn parse_keywords(raw: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut chars = raw.chars();

    while let Some(character) = chars.next() {
        if items.len() == MAX_KEYWORDS {
            break;
        }

        match character {
            '\\' => match chars.next() {
                Some(';') => push_bounded(&mut current, ';'),
                Some('s') => push_bounded(&mut current, ' '),
                Some('n') => push_bounded(&mut current, '\n'),
                Some('t') => push_bounded(&mut current, '\t'),
                Some('r') => push_bounded(&mut current, '\r'),
                Some('\\') => push_bounded(&mut current, '\\'),
                Some(other) => {
                    push_bounded(&mut current, '\\');
                    push_bounded(&mut current, other);
                }
                None => push_bounded(&mut current, '\\'),
            },
            ';' => push_keyword(&mut items, &mut current),
            other => push_bounded(&mut current, other),
        }
    }

    if items.len() < MAX_KEYWORDS {
        push_keyword(&mut items, &mut current);
    }

    items
}

fn push_bounded(target: &mut String, ch: char) {
    if target.len() + ch.len_utf8() <= MAX_KEYWORD_BYTES {
        target.push(ch);
    }
}

fn push_keyword(items: &mut Vec<String>, current: &mut String) {
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        items.push(trimmed.to_owned());
    }

    current.clear();
}

fn flag(group: &Section, key: &str) -> bool {
    group.get(key) == Some("true")
}

#[cfg(test)]
mod tests;
