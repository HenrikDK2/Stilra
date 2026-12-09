//! The on-screen questions and their single-key answers.

use super::layout::{PLUGE_BARS, WHITE_BARS, WHITE_FIRST};

/// How a question takes its answer.
#[derive(Clone, Copy)]
pub enum Input {
    /// `digits` digit keys naming a value in `min..=max`, or `n` for none.
    Number { digits: usize, min: u32, max: u32 },
    /// One of the listed keys.
    Choice(&'static str),
}

pub struct Question {
    pub id: &'static str,
    /// At most 90 characters: it must fit the card's header line.
    pub prompt: &'static str,
    pub input: Input,
}

const PATCH_KEYS: &str = "123456789";

pub const QUESTIONS: [Question; 6] = [
    Question {
        id: "pluge",
        prompt: "First dark bar you can tell from black? Type its 2 digits, n = none",
        input: Input::Number {
            digits: 2,
            min: 0,
            max: PLUGE_BARS as u32 - 1,
        },
    },
    Question {
        id: "gamma50",
        prompt: "Which patch 1-9 matches the 50% line pattern? Squint, step back",
        input: Input::Choice(PATCH_KEYS),
    },
    Question {
        id: "gamma25",
        prompt: "Which patch 1-9 matches the 25% line pattern?",
        input: Input::Choice(PATCH_KEYS),
    },
    Question {
        id: "gamma12.5",
        prompt: "Which patch 1-9 matches the 12.5% line pattern?",
        input: Input::Choice(PATCH_KEYS),
    },
    Question {
        id: "clip",
        prompt: "First white bar after which all look the same? Type its 3 digits, n = none",
        input: Input::Number {
            digits: 3,
            min: WHITE_FIRST,
            max: WHITE_FIRST + WHITE_BARS as u32 - 1,
        },
    },
    Question {
        id: "banding",
        prompt: "Do you see steps (banding) in the bottom gradient? y = yes, n = no",
        input: Input::Choice("yn"),
    },
];

/// The character of a Linux evdev key code: digits (row and keypad), `n`, `y`.
pub fn key_char(code: u32) -> Option<char> {
    const ROW: &[u8; 10] = b"1234567890";
    const KEYPAD: [(u32, char); 10] = [
        (82, '0'),
        (79, '1'),
        (80, '2'),
        (81, '3'),
        (75, '4'),
        (76, '5'),
        (77, '6'),
        (71, '7'),
        (72, '8'),
        (73, '9'),
    ];

    match code {
        2..=11 => Some(ROW[(code - 2) as usize] as char),
        49 => Some('n'),
        21 => Some('y'),
        _ => KEYPAD
            .iter()
            .find_map(|(keypad, digit)| (*keypad == code).then_some(*digit)),
    }
}

/// Typed-so-far state of the current question.
#[derive(Default)]
pub struct Entry {
    pub typed: String,
}

impl Entry {
    /// Feeds one key; returns the answer when it completes.
    pub fn press(&mut self, input: Input, key: char) -> Option<String> {
        match input {
            Input::Choice(keys) => keys.contains(key).then(|| key.to_string()),
            Input::Number { digits, min, max } => {
                if key == 'n' {
                    return Some("none".into());
                }

                if !key.is_ascii_digit() {
                    return None;
                }

                self.typed.push(key);

                if self.typed.len() < digits {
                    return None;
                }

                let value = self.typed.parse::<u32>().ok();
                self.typed.clear();

                value
                    .filter(|value| (min..=max).contains(value))
                    .map(|value| value.to_string())
            }
        }
    }

    pub fn clear(&mut self) {
        self.typed.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_digits_complete_a_pluge_answer() {
        let mut entry = Entry::default();
        let input = QUESTIONS[0].input;

        assert_eq!(entry.press(input, '0'), None);
        assert_eq!(entry.press(input, '9'), Some("9".into()));
        assert_eq!(entry.press(input, '3'), None);
        assert_eq!(
            entry.press(input, '0'),
            None,
            "30 is out of range and restarts"
        );
        assert_eq!(entry.press(input, 'n'), Some("none".into()));
    }

    #[test]
    fn choices_ignore_other_keys() {
        let mut entry = Entry::default();

        assert_eq!(entry.press(QUESTIONS[1].input, 'y'), None);
        assert_eq!(entry.press(QUESTIONS[1].input, '7'), Some("7".into()));
        assert_eq!(entry.press(QUESTIONS[5].input, 'y'), Some("y".into()));
    }

    #[test]
    fn evdev_codes_map_to_digits() {
        assert_eq!(key_char(2), Some('1'));
        assert_eq!(key_char(11), Some('0'));
        assert_eq!(key_char(81), Some('3'));
        assert_eq!(key_char(49), Some('n'));
        assert_eq!(key_char(30), None);
    }
}
