use std::ops::Range;
use stilra_ui::{TextEdit, TextStorage};

/// Keeps letters only, at most four.
#[derive(Default)]
struct Letters(String);

impl TextStorage for Letters {
    fn text(&self) -> &str {
        &self.0
    }

    fn replace_text(&mut self, range: Range<usize>, value: &str) -> bool {
        let room = 4 - (self.0.chars().count() - self.0[range.clone()].chars().count());
        let kept: String = value
            .chars()
            .filter(|ch| ch.is_alphabetic())
            .take(room)
            .collect();
        if kept.is_empty() && !value.is_empty() {
            return false;
        }
        self.0.replace_range(range, &kept);
        true
    }
}

#[test]
fn the_caret_follows_what_storage_kept_of_an_insertion() {
    let mut edit = TextEdit::with_storage(Letters::default(), 0);
    edit.replace("a1b2");
    assert_eq!(edit.value(), "ab");
    edit.insert('3');
    assert_eq!(edit.value(), "ab", "nothing kept, nothing moves");
    edit.replace("cdefg");
    assert_eq!(edit.value(), "abcd");
    edit.insert('x');
    assert_eq!(edit.value(), "abcd");
    edit.insert('\u{8}');
    edit.backspace();
    assert_eq!(edit.value(), "abc");
    edit.insert('z');
    assert_eq!(edit.value(), "abcz");
}

#[test]
fn replacing_a_selection_with_rejected_text_keeps_the_selection() {
    let mut edit = TextEdit::with_storage(Letters::default(), 0);
    edit.replace("abcd");
    edit.select_all();
    assert!(!edit.replace("123"));
    assert_eq!(edit.value(), "abcd");
    assert_eq!(edit.selected_text(), "abcd");
    assert!(edit.replace("xy"));
    assert_eq!(edit.value(), "xy");
}
