use super::{MenuKind, commands::Choice, custom::Custom};

/// Configured entries of the file, folder and background context menus.
///
/// An unset list keeps the built-in menu. A set list shows only the named
/// actions, in the listed order; names that do not apply to a menu are skipped.
/// A name that is not built in refers to a custom `action`.
#[derive(Default, Clone)]
pub(in crate::app) struct Layout {
    file: Option<Vec<Entry>>,
    folder: Option<Vec<Entry>>,
    background: Option<Vec<Entry>>,
}

#[derive(Clone, PartialEq)]
enum Entry {
    Builtin(Choice<'static>),
    Action(String),
}

const NAMES: [(&str, Choice<'static>); 23] = [
    ("open", Choice::Open),
    ("open-with", Choice::OpenWith),
    ("run-in-terminal", Choice::RunInTerminal),
    ("edit", Choice::Edit),
    ("cut", Choice::Cut),
    ("copy", Choice::Copy),
    ("paste", Choice::Paste),
    ("rename", Choice::Rename),
    ("trash", Choice::Trash),
    ("delete", Choice::Delete),
    ("properties", Choice::Properties),
    ("share", Choice::Share),
    ("compress", Choice::Compress),
    ("extract-here", Choice::ExtractHere),
    ("extract-trash", Choice::ExtractTrash),
    ("flash", Choice::Flash),
    ("new-folder", Choice::NewFolder),
    ("new-file", Choice::NewFile),
    ("terminal", Choice::Terminal),
    ("bookmark", Choice::Bookmark),
    ("new-window", Choice::NewWindow),
    ("hidden", Choice::Hidden),
    ("sort", Choice::SortMenu),
];

impl Layout {
    /// Sets one menu's entries from words in `files { menu { KEY = ... } }`.
    /// `none` hides every entry. Returns `false` for an unknown menu key.
    pub fn set(&mut self, key: &str, words: &[String]) -> bool {
        let slot = match key {
            "file" => &mut self.file,
            "folder" => &mut self.folder,
            "background" => &mut self.background,
            _ => return false,
        };

        let mut entries: Vec<Entry> = Vec::new();

        for word in words.iter().filter(|word| *word != "none") {
            let entry = NAMES.iter().find(|(name, _)| name == word).map_or_else(
                || Entry::Action(word.clone()),
                |&(_, choice)| Entry::Builtin(choice),
            );

            if !entries.contains(&entry) {
                entries.push(entry);
            }
        }

        *slot = Some(entries);

        true
    }

    /// Action names no `action` block defines, for a config warning.
    pub fn unknown(&self, actions: &[Custom]) -> Vec<&str> {
        [&self.file, &self.folder, &self.background]
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| match entry {
                Entry::Action(id) if !actions.iter().any(|action| action.id == *id) => {
                    Some(id.as_str())
                }
                _ => None,
            })
            .collect()
    }

    /// The choices to show for `kind`, with custom action names resolved to `actions`.
    pub fn resolve(&self, kind: MenuKind, actions: &[Custom]) -> Option<Vec<Choice<'static>>> {
        let entries = match kind {
            MenuKind::Context { .. } | MenuKind::Archive { .. } => &self.file,
            MenuKind::Folder { .. } => &self.folder,
            MenuKind::Empty { .. } => &self.background,
            _ => return None,
        };

        entries.as_ref().map(|entries| {
            entries
                .iter()
                .filter_map(|entry| match entry {
                    Entry::Builtin(choice) => Some(*choice),
                    // perf-ok: small bounded `actions`; linear scan beats building an index
                    Entry::Action(id) => actions
                        .iter()
                        .position(|action| action.id == *id)
                        .map(Choice::Custom),
                })
                .collect()
        })
    }
}

/// Equal when two rows are the same configured action in different menus.
pub(super) fn same(first: Choice<'_>, second: Choice<'_>) -> bool {
    canonical(first) == canonical(second)
}

fn canonical(choice: Choice<'_>) -> Choice<'_> {
    match choice {
        Choice::Run => Choice::Open,
        Choice::BookmarkCurrent => Choice::Bookmark,
        Choice::PasteInto => Choice::Paste,
        other => other,
    }
}
