pub mod field;
pub use field::Caret;
mod pointer;
mod units;
mod wrapped;
pub use pointer::FieldPointer;
pub use units::{EditDirection, EditSelection, EditUnit};

use std::{
    cell::Cell,
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::Rect;

static NEXT_PASTE: AtomicU64 = AtomicU64::new(1);

/// UTF-8 backing storage for a text field. Credentials use erasable storage.
///
/// ```text
/// use stilra_ui_core::TextStorage;
/// let mut value = String::new();
/// value.replace_text(0..0, "Text");
/// assert_eq!(value.text(), "Text");
/// ```
pub trait TextStorage {
    const TRANSIENT: bool = true;

    fn text(&self) -> &str;
    fn replace_text(&mut self, range: Range<usize>, value: &str) -> bool;

    fn erase_temporary(_: &mut [u8]) {}
}

impl TextStorage for String {
    const TRANSIENT: bool = false;

    fn text(&self) -> &str {
        self
    }

    fn replace_text(&mut self, range: Range<usize>, value: &str) -> bool {
        self.replace_range(range, value);
        true
    }
}

/// Single-line UTF-8 editing state with a byte-range selection.
///
/// ```text
/// let mut edit = stilra_ui_core::TextEdit::new("old.txt".into(), 3);
/// edit.insert('a');
/// assert_eq!(edit.value(), "a.txt");
/// ```
pub struct TextEdit<B = String> {
    value: B,
    anchor: usize,
    cursor: usize,
    /// At a shared wrap boundary the caret belongs to the preceding row.
    upstream: bool,
    scroll: Cell<i32>,
    caret: Caret,
    pointer: pointer::PointerState,
    mask_scroll: Cell<usize>,
    paste: Option<u64>,
}

impl TextEdit {
    pub fn new(value: String, prefix: usize) -> Self {
        Self::with_storage(value, prefix)
    }
}

impl Default for TextEdit {
    fn default() -> Self {
        Self::new(String::new(), 0)
    }
}

impl<B: TextStorage> TextEdit<B> {
    pub fn with_storage(value: B, prefix: usize) -> Self {
        let text = value.text();
        let end = text.floor_char_boundary(prefix.min(text.len()));

        Self {
            value,
            anchor: 0,
            cursor: end,
            upstream: false,
            scroll: Cell::new(0),
            caret: Caret::default(),
            pointer: pointer::PointerState::default(),
            mask_scroll: Cell::new(0),
            paste: None,
        }
    }

    pub fn value(&self) -> &str {
        self.value.text()
    }

    pub fn is_empty(&self) -> bool {
        self.value().is_empty()
    }

    pub fn clear(&mut self) {
        self.select_all();
        self.replace("");
        self.scroll.set(0);
    }

    /// Run a consuming storage operation and reset the editor positions.
    pub fn consume<R>(&mut self, use_value: impl FnOnce(&mut B) -> R) -> R {
        self.move_to(0, EditSelection::Collapse);
        self.scroll.set(0);

        use_value(&mut self.value)
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn selected_text(&self) -> &str {
        &self.value()[self.selection()]
    }

    /// Begin an asynchronous paste. New input, blur or another request invalidates it.
    pub fn begin_paste(&mut self) -> u64 {
        let token = NEXT_PASTE.fetch_add(1, Ordering::Relaxed);
        self.paste = Some(token);

        token
    }

    /// Insert clipboard text for the current request, dropping line breaks and controls.
    pub fn finish_paste_text(&mut self, token: u64, value: &str) -> bool {
        if self.paste != Some(token) {
            return false;
        }

        self.paste = None;

        if value.is_empty() {
            return false;
        }

        if value.chars().any(char::is_control) {
            let value: String = value
                .chars()
                .filter(|character| !character.is_control())
                .collect();
            let changed = !value.is_empty() && self.replace(&value);
            B::erase_temporary(&mut value.into_bytes());
            changed
        } else {
            self.replace(value)
        }
    }

    pub fn select_all(&mut self) {
        self.paste = None;
        self.anchor = 0;
        self.upstream = false;
        self.cursor = self.value().len();
    }

    pub fn home(&mut self) {
        self.move_to(0, EditSelection::Collapse);
    }

    pub fn end(&mut self) {
        self.move_to(self.value().len(), EditSelection::Collapse);
    }

    pub fn left(&mut self) {
        self.move_caret(
            EditDirection::Backward,
            EditUnit::Character,
            EditSelection::Collapse,
        );
    }

    pub fn right(&mut self) {
        self.move_caret(
            EditDirection::Forward,
            EditUnit::Character,
            EditSelection::Collapse,
        );
    }

    pub fn backspace(&mut self) {
        self.delete_toward(EditDirection::Backward, EditUnit::Character);
    }

    pub fn insert(&mut self, character: char) {
        self.replace(character.encode_utf8(&mut [0; 4]));
    }

    /// Replace the selected text and collapse the selection after what the
    /// storage kept of the insertion.
    pub fn replace(&mut self, value: &str) -> bool {
        let selection = self.selection();
        let Some(value) = field::fit_room(value, self.value().len() - selection.len()) else {
            self.paste = None;
            return false;
        };
        let retained = self.value().len() - selection.len();
        let start = selection.start;
        let changed = self.value.replace_text(selection, value);

        if changed {
            // Storage may keep less than it was given, so measure what stayed.
            self.move_to(
                start + self.value().len() - retained,
                EditSelection::Collapse,
            );
        }

        changed
    }

    pub fn boundary(&mut self, end: bool, extend: bool) {
        self.move_to_edge(EditDirection::from(end), EditSelection::from(extend));
    }

    pub fn move_to_edge(&mut self, direction: EditDirection, selection: EditSelection) {
        let edge = match direction {
            EditDirection::Backward => 0,
            EditDirection::Forward => self.value().len(),
        };

        self.move_to(edge, selection);
    }

    pub fn arrow(&mut self, forward: bool, word: bool, extend: bool) {
        self.move_caret(forward.into(), word.into(), extend.into());
    }

    /// Move by one character or word, optionally retaining the anchor.
    /// ```text
    /// use stilra_ui_core::{EditDirection, EditSelection, EditUnit, TextEdit};
    /// let mut edit = TextEdit::new("one café".into(), 0);
    /// edit.move_to_edge(EditDirection::Forward, EditSelection::Collapse);
    /// edit.move_caret(EditDirection::Backward, EditUnit::Word, EditSelection::Extend);
    /// assert_eq!(&edit.value()[edit.selection()], "café");
    /// ```
    pub fn move_caret(&mut self, direction: EditDirection, unit: EditUnit, anchor: EditSelection) {
        let selection = self.selection();

        let position = if anchor == EditSelection::Collapse
            && unit == EditUnit::Character
            && !selection.is_empty()
        {
            match direction {
                EditDirection::Backward => selection.start,
                EditDirection::Forward => selection.end,
            }
        } else {
            match unit {
                EditUnit::Character => self.character_boundary(direction),
                EditUnit::Word => self.word_boundary(direction),
            }
        };
        self.move_to(position, anchor);
    }

    pub fn delete(&mut self, forward: bool, word: bool) {
        self.delete_toward(forward.into(), word.into());
    }

    pub fn delete_toward(&mut self, direction: EditDirection, unit: EditUnit) {
        if self.selection().is_empty() {
            self.move_caret(direction, unit, EditSelection::Extend);
        }

        self.replace("");
    }

    /// Start a fresh blink cycle after focus or editing input.
    pub fn restart_caret(&mut self, monotonic_ns: u64) {
        self.paste = None;
        self.caret.restart(monotonic_ns);
    }

    /// Return the next monotonic deadline in nanoseconds and damage if visibility changed.
    pub fn advance_caret(&mut self, monotonic_ns: u64, scale: u32) -> (Option<u64>, Option<Rect>) {
        self.caret.advance(monotonic_ns, scale)
    }

    pub fn stop_caret(&mut self) {
        self.paste = None;
        self.caret.stop();
    }

    pub fn caret_idle(&self) -> bool {
        self.caret.idle()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    fn move_to(&mut self, position: usize, selection: EditSelection) {
        self.paste = None;
        self.upstream = false;
        self.cursor = position;

        if selection == EditSelection::Collapse {
            self.anchor = position;
        }
    }

    fn character_boundary(&self, direction: EditDirection) -> usize {
        if direction == EditDirection::Forward {
            self.cursor
                + self.value()[self.cursor..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8)
        } else {
            self.value()[..self.cursor]
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index)
        }
    }

    fn word_boundary(&self, direction: EditDirection) -> usize {
        let word = |character: char| character.is_alphanumeric() || character == '_';
        let bytes = |character: char| character.len_utf8();

        if direction == EditDirection::Forward {
            let tail = &self.value()[self.cursor..];
            let skip: usize = tail
                .chars()
                .take_while(|character| !word(*character))
                .map(bytes)
                .sum();
            let length: usize = tail[skip..]
                .chars()
                .take_while(|character| word(*character))
                .map(bytes)
                .sum();
            self.cursor + skip + length
        } else {
            let head = &self.value()[..self.cursor];
            let skip: usize = head
                .chars()
                .rev()
                .take_while(|character| !word(*character))
                .map(bytes)
                .sum();
            let length: usize = head[..head.len() - skip]
                .chars()
                .rev()
                .take_while(|character| word(*character))
                .map(bytes)
                .sum();
            self.cursor - skip - length
        }
    }
}

impl From<bool> for EditDirection {
    fn from(forward: bool) -> Self {
        if forward {
            Self::Forward
        } else {
            Self::Backward
        }
    }
}

impl From<bool> for EditUnit {
    fn from(word: bool) -> Self {
        if word { Self::Word } else { Self::Character }
    }
}

impl From<bool> for EditSelection {
    fn from(extend: bool) -> Self {
        if extend { Self::Extend } else { Self::Collapse }
    }
}
