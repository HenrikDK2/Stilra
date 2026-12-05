mod field;

use std::ops::Range;

/// Single-line UTF-8 editing state with a byte-range selection.
///
/// ```
/// let mut edit = stilra_ui::TextEdit::new("old.txt".into(), 3);
/// edit.insert('a');
/// assert_eq!(edit.value(), "a.txt");
/// ```
pub struct TextEdit {
    value: String,
    selection: Range<usize>,
}

impl TextEdit {
    pub fn new(value: String, prefix: usize) -> Self {
        let end = value.floor_char_boundary(prefix.min(value.len()));
        Self {
            value,
            selection: 0..end,
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    pub fn select_all(&mut self) {
        self.selection = 0..self.value.len();
    }

    pub fn home(&mut self) {
        self.selection = 0..0;
    }

    pub fn end(&mut self) {
        let end = self.value.len();
        self.selection = end..end;
    }

    pub fn left(&mut self) {
        let start = if self.selection.is_empty() {
            self.value[..self.selection.start]
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index)
        } else {
            self.selection.start
        };
        self.selection = start..start;
    }

    pub fn right(&mut self) {
        let end = if self.selection.is_empty() {
            self.selection.end
                + self.value[self.selection.end..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8)
        } else {
            self.selection.end
        };
        self.selection = end..end;
    }

    pub fn backspace(&mut self) {
        let end = self.selection.end;

        if self.selection.is_empty() {
            self.left();
            self.selection.end = end;
        }

        self.replace("");
    }

    pub fn insert(&mut self, character: char) {
        self.replace(character.encode_utf8(&mut [0; 4]));
    }

    fn replace(&mut self, value: &str) {
        self.value.replace_range(self.selection.clone(), value);
        let cursor = self.selection.start + value.len();
        self.selection = cursor..cursor;
    }
}
