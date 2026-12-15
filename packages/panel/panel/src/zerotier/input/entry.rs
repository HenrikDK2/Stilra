//! Text storage of the panel's fields. A nickname field refuses what a name
//! cannot hold as it is typed or pasted, so a finished entry is almost always valid.
use panel_system::zerotier::{MAX_CHARS, typed};
use std::ops::{Deref, DerefMut, Range};
use stilra_ui::{TextEdit, TextStorage};

#[derive(Default)]
pub(crate) struct Entry {
    text: String,
    name: bool,
}

impl TextStorage for Entry {
    const TRANSIENT: bool = false;

    fn text(&self) -> &str {
        &self.text
    }

    fn replace_text(&mut self, range: Range<usize>, value: &str) -> bool {
        if !self.name || value.is_empty() {
            self.text.replace_range(range, value);
            return true;
        }
        let kept = self.text.chars().count() - self.text[range.clone()].chars().count();
        let value: String = typed(value)
            .chars()
            .take(MAX_CHARS.saturating_sub(kept))
            .collect();
        // Rejected text must not turn replacing a selection into deleting it.
        if value.is_empty() {
            return false;
        }
        self.text.replace_range(range, &value);
        true
    }
}

/// The one edit state of the popup: the network ID to join, or a device name.
pub(crate) struct Field(TextEdit<Entry>);

impl Default for Field {
    fn default() -> Self {
        Self::plain("")
    }
}

impl Field {
    pub(crate) fn plain(text: &str) -> Self {
        Self(Self::edit(text, false))
    }

    /// A device name, all selected, as when renaming starts.
    pub(crate) fn name(text: &str) -> Self {
        let mut edit = Self::edit(text, true);
        edit.select_all();
        Self(edit)
    }

    fn edit(text: &str, name: bool) -> TextEdit<Entry> {
        let mut edit = TextEdit::with_storage(Entry::default(), 0);
        edit.consume(|entry| entry.name = name);
        edit.replace(text);
        edit
    }
}

impl Deref for Field {
    type Target = TextEdit<Entry>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Field {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_field_drops_hidden_characters_and_stops_at_the_cap() {
        let mut field = Field::name("");
        field.replace("Ann\u{202e}’s\u{200b} laptop");
        assert_eq!(field.value(), "Ann’s laptop");
        field.replace(&"x".repeat(100));
        assert_eq!(field.value().chars().count(), MAX_CHARS);
        field.insert('y');
        assert_eq!(field.value().chars().count(), MAX_CHARS);
        field.insert('\u{7}');
        field.select_all();
        assert!(
            !field.replace("\u{200b}"),
            "a selection is not deleted by junk"
        );
        assert_eq!(field.selected_text().chars().count(), MAX_CHARS);
        field.replace("Bo");
        field.insert('b');
        assert_eq!(field.value(), "Bob");
    }

    #[test]
    fn a_plain_field_keeps_whatever_is_typed() {
        let mut field = Field::plain("8056c2e21c");
        field.end();
        field.replace(&"0".repeat(80));
        assert_eq!(field.value().len(), 90);
    }
}
