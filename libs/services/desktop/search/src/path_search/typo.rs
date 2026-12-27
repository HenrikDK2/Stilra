use std::ops::ControlFlow;

use super::{Normalization, words};

/// Short tokens stay literal. Longer ones can afford a second typo without
/// flooding Seek's small result list with unrelated names.
pub(super) struct Token {
    pub(super) text: String,
    budget: u8,
    letters: u32,
    head: u32,
}

impl Token {
    pub fn new(text: &str) -> Self {
        let budget = match text.chars().count() {
            0..=3 => 0,
            4..=7 => 1,
            _ => 2,
        };
        Self {
            text: text.to_owned(),
            budget,
            letters: letters(text),
            head: text
                .chars()
                .take(3)
                .fold(0, |mask, c| mask | 1_u32.rotate_left(c as u32)),
        }
    }

    pub fn could_match(&self, letters: u32) -> bool {
        (self.letters & !letters).count_ones() <= u32::from(self.budget)
    }

    pub fn edits(
        &self,
        name: &str,
        original: Option<&str>,
        normalization: Normalization,
    ) -> Option<usize> {
        if name.contains(self.text.as_str()) {
            return Some(0);
        }

        if self.budget == 0 {
            return None;
        }

        // Anchor at word and CamelCase starts while keeping the suffix intact so a
        // query such as "repotr.pdf" can match across the extension separator.
        let ascii = self.text.is_ascii() && name.is_ascii();
        let mut best = None;
        words::for_each_word_start(name, original, normalization, |index| {
            // Even two edits leave at least one of the first three query
            // characters in the first three candidate characters.
            let suffix = &name[index..];
            if suffix
                .chars()
                .take(3)
                .any(|c| self.head & 1_u32.rotate_left(c as u32) != 0)
            {
                let matches = |limit| {
                    if ascii {
                        within(suffix.bytes(), self.text.bytes(), limit)
                    } else {
                        within(suffix.chars(), self.text.chars(), limit)
                    }
                };
                if matches(1) {
                    best = Some(1);
                    return ControlFlow::Break(());
                }

                if self.budget == 2 && best.is_none() && matches(2) {
                    best = Some(2);
                }
            }

            ControlFlow::Continue(())
        });
        best
    }
}

/// Compare a prefix, branching only on a mismatch. At most two edits, so
/// neither recursion depth nor temporary storage grows with the query.
fn within<I: Iterator + Clone>(mut word: I, mut query: I, budget: u8) -> bool
where
    I::Item: Eq,
{
    loop {
        let before_query = query.clone();
        let Some(want) = query.next() else {
            return true;
        };

        let before_word = word.clone();
        let Some(got) = word.next() else {
            return query.take(usize::from(budget)).count() < usize::from(budget);
        };

        if want == got {
            continue;
        }

        // After the last edit the remainder must be a literal prefix.
        let matches = |mut word: I, mut query: I| {
            if budget == 1 {
                query.all(|want| word.next() == Some(want))
            } else {
                within(word, query, budget - 1)
            }
        };
        // Substitution, extra query or candidate letter, then a swap.
        return matches(word.clone(), query.clone())
            || matches(before_word, query.clone())
            || matches(word.clone(), before_query)
            || (word.next() == Some(want) && query.next() == Some(got) && matches(word, query));
    }
}

/// Each missing bit requires at least one deletion or substitution. Hash
/// collisions only admit extra candidates for the full check. Use one bit
/// per scalar (not byte), so a multibyte typo costs just one edit.
pub fn letters(text: &str) -> u32 {
    text.chars().fold(0, |mask, ch| {
        // Keep digits and separators from filling the bits for a..z.
        let bit = match ch {
            'a'..='z' => ch as u32 - 'a' as u32,
            _ => 26 + ch as u32 % 6,
        };
        mask | (1 << bit)
    })
}

#[cfg(test)]
mod tests {
    use super::{Normalization, Token, letters};

    // The journey keyboard only types US layout characters.
    #[test]
    fn multibyte_characters_count_once_for_typo_limits_and_filtering() {
        for (query, name, edits) in [
            ("猫写真", "猫真写", None),
            ("猫の写真", "猫の真写", Some(1)),
            ("münhcen", "münchen", Some(1)),
            ("résumé", "resume", None),
            ("библиоткеа", "библиотека", Some(1)),
            ("école", "ecole", Some(1)),
        ] {
            let token = Token::new(query);
            if edits.is_some() {
                assert!(token.could_match(letters(name)), "{query}");
            }

            assert_eq!(
                token.edits(name, None, Normalization::Lowercase),
                edits,
                "{query}"
            );
        }
    }
}
