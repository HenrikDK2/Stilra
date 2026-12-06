pub(crate) mod field;

use std::{
    cell::Cell,
    ops::Range,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::Rect;

static NEXT_PASTE: AtomicU64 = AtomicU64::new(1);

/// Single-line UTF-8 editing state with a byte-range selection.
///
/// ```
/// let mut edit = stilra_ui::TextEdit::new("old.txt".into(), 3);
/// edit.insert('a');
/// assert_eq!(edit.value(), "a.txt");
/// ```
pub struct TextEdit {
    value: String,
    anchor: usize,
    cursor: usize,
    scroll: Cell<i32>,
    caret: Cell<Option<Rect>>,
    blink_start: Option<u64>,
    caret_visible: bool,
    caret_idle: bool,
    paste: Option<u64>,
}

impl TextEdit {
    pub fn new(value: String, prefix: usize) -> Self {
        let end = value.floor_char_boundary(prefix.min(value.len()));
        Self {
            value,
            anchor: 0,
            cursor: end,
            scroll: Cell::new(0),
            caret: Cell::new(None),
            blink_start: None,
            caret_visible: true,
            caret_idle: false,
            paste: None,
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn selected_text(&self) -> &str {
        &self.value[self.selection()]
    }

    /// Begin an asynchronous paste. New input, blur or another request invalidates it.
    pub fn begin_paste(&mut self) -> u64 {
        let token = NEXT_PASTE.fetch_add(1, Ordering::Relaxed);
        self.paste = Some(token);

        token
    }

    /// Insert clipboard text for the current request, dropping line breaks and controls.
    pub fn finish_paste(&mut self, token: u64, mut value: String) -> bool {
        if self.paste != Some(token) {
            return false;
        }

        self.paste = None;
        value.retain(|character| !character.is_control());

        if value.is_empty() {
            return false;
        }

        self.replace(&value);

        true
    }

    pub fn select_all(&mut self) {
        self.paste = None;
        self.anchor = 0;
        self.cursor = self.value.len();
    }

    pub fn home(&mut self) {
        self.move_to(0, false);
    }

    pub fn end(&mut self) {
        self.move_to(self.value.len(), false);
    }

    pub fn left(&mut self) {
        self.arrow(false, false, false);
    }

    pub fn right(&mut self) {
        self.arrow(true, false, false);
    }

    pub fn backspace(&mut self) {
        self.delete(false, false);
    }

    pub fn insert(&mut self, character: char) {
        self.replace(character.encode_utf8(&mut [0; 4]));
    }

    /// Replace the selected text and collapse the selection after the insertion.
    pub fn replace(&mut self, value: &str) {
        let selection = self.selection();
        let cursor = selection.start + value.len();
        self.value.replace_range(selection, value);
        self.move_to(cursor, false);
    }

    pub fn boundary(&mut self, end: bool, extend: bool) {
        self.move_to(if end { self.value.len() } else { 0 }, extend);
    }

    fn select_word(&mut self, position: usize) {
        let word = |character: char| character.is_alphanumeric() || character == '_';
        let class = self.value[position..]
            .chars()
            .next()
            .or_else(|| self.value[..position].chars().next_back())
            .is_some_and(word);
        let left: usize = self.value[..position]
            .chars()
            .rev()
            .take_while(|character| word(*character) == class)
            .map(char::len_utf8)
            .sum();
        let right: usize = self.value[position..]
            .chars()
            .take_while(|character| word(*character) == class)
            .map(char::len_utf8)
            .sum();
        self.anchor = position - left;
        self.cursor = position + right;
    }

    pub fn arrow(&mut self, forward: bool, word: bool, extend: bool) {
        let selection = self.selection();

        let position = if !extend && !word && !selection.is_empty() {
            if forward {
                selection.end
            } else {
                selection.start
            }
        } else if word {
            self.word_boundary(forward)
        } else {
            self.character_boundary(forward)
        };
        self.move_to(position, extend);
    }

    pub fn delete(&mut self, forward: bool, word: bool) {
        if self.selection().is_empty() {
            self.arrow(forward, word, true);
        }

        self.replace("");
    }

    /// Start a fresh blink cycle after focus or editing input.
    pub fn restart_caret(&mut self, now: u64) {
        self.paste = None;
        self.blink_start = Some(now);
        self.caret_visible = true;
        self.caret_idle = false;
    }

    /// Return the next monotonic deadline and damage if visibility changed.
    pub fn advance_caret(&mut self, now: u64, time_scale: u32) -> (Option<u64>, Option<Rect>) {
        if self.caret_idle {
            return (None, None);
        }

        if self.blink_start.is_none() {
            self.restart_caret(now);
        }

        let start = self.blink_start.unwrap_or(now);
        let scale = u64::from(time_scale.max(1));
        let elapsed = now.saturating_sub(start).saturating_mul(scale);
        let period = 1_100_000_000;
        let on = period * 2 / 3;
        let idle = 10_000_000_000;
        let phase = elapsed % period;
        let visible = elapsed >= idle || phase < on;
        self.caret_idle = elapsed >= idle;
        let damage = (self.caret_visible != visible)
            .then(|| self.caret.get())
            .flatten();
        self.caret_visible = visible;
        let next = if phase < on { on } else { period };
        let deadline =
            (elapsed < idle).then(|| start + (elapsed - phase + next).min(idle).div_ceil(scale));

        (deadline, damage)
    }

    pub fn stop_caret(&mut self) {
        self.paste = None;
        self.blink_start = None;
        self.caret_visible = true;
        self.caret_idle = false;
        self.caret.set(None);
    }

    pub fn caret_idle(&self) -> bool {
        self.caret_idle
    }

    fn move_to(&mut self, position: usize, extend: bool) {
        self.paste = None;
        self.cursor = position;

        if !extend {
            self.anchor = position;
        }
    }

    fn character_boundary(&self, forward: bool) -> usize {
        if forward {
            self.cursor
                + self.value[self.cursor..]
                    .chars()
                    .next()
                    .map_or(0, char::len_utf8)
        } else {
            self.value[..self.cursor]
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index)
        }
    }

    fn word_boundary(&self, forward: bool) -> usize {
        let word = |character: char| character.is_alphanumeric() || character == '_';
        let bytes = |character: char| character.len_utf8();

        if forward {
            let tail = &self.value[self.cursor..];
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
            let head = &self.value[..self.cursor];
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
