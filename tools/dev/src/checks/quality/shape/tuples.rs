//! Explicit tuples in signatures, fields and local bindings.
use super::{Reader, Word};

fn separate(words: &[Word]) -> Vec<&[Word]> {
    let mut depth = 0usize;
    words
        .split(|token| match token.text.as_str() {
            "<" => {
                depth += 1;
                false
            }
            ">" => {
                depth = depth.saturating_sub(1);
                false
            }
            "," => depth == 0,
            _ => false,
        })
        .filter(|group| !group.is_empty())
        .collect()
}

fn typed_count(input: &[Word]) -> usize {
    if let [pattern, colon, rest @ ..] = input
        && pattern.text == "("
        && colon.text == ":"
    {
        let written = rest.iter().find(|word| {
            !word.text.starts_with('\'') && !matches!(word.text.as_str(), "&" | "mut")
        });
        if written.is_some_and(|word| word.text == "(") {
            return separate(&pattern.inside).len().max(1);
        }
    }
    1
}

impl Reader<'_> {
    pub(super) fn signature(&mut self, signature: &[Word]) {
        let Some(open) = signature
            .iter()
            .position(|word| matches!(word.text.as_str(), "(" | "{" | ";"))
        else {
            return;
        };

        if signature[open].text != "(" || open < 2 {
            return;
        }

        let args = &signature[open];
        let parts = separate(&args.inside);
        let mut count = 0;
        for input in &parts {
            let width = typed_count(input);
            if parts.len() > 1 && width >= 3 {
                self.mark(
                    "packed-arguments",
                    input[0].first,
                    input[input.len() - 1].last,
                );
            }

            count += width;
        }

        if count > 6 && parts.len() <= 6 {
            self.mark("packed-arguments", signature[0].first, args.last);
        }

        if signature
            .get(open + 1)
            .is_some_and(|word| word.text == "->")
        {
            let result = &signature[open + 2..];
            let length = result
                .iter()
                .take_while(|w| !matches!(w.text.as_str(), "{" | ";" | "where"))
                .count();
            self.tuple_type(&result[..length]);
        }
    }

    pub(super) fn fields(&mut self, words: &[Word]) {
        for field in separate(words) {
            if let Some(colon) = field.iter().position(|word| word.text == ":") {
                self.tuple_type(&field[colon + 1..]);
            }
        }
    }

    fn tuple_type(&mut self, words: &[Word]) {
        if words.iter().any(|w| {
            matches!(
                w.text.as_str(),
                "BinaryHeap"
                    | "BTreeSet"
                    | "BTreeMap"
                    | "Reverse"
                    | "fn"
                    | "Fn"
                    | "FnOnce"
                    | "FnMut"
            )
        }) {
            return;
        }

        for word in words.iter().filter(|w| w.text == "(") {
            let elements = separate(&word.inside);
            if elements.len() < 3
                || elements
                    .iter()
                    .flat_map(|part| part.iter())
                    .any(|v| !v.inside.is_empty())
            {
                continue;
            }

            let mut types = std::collections::BTreeSet::new();
            for element in elements {
                let spelling: Vec<_> = element.iter().map(|w| w.text.as_str()).collect();
                if !types.insert(spelling) {
                    self.mark("unnamed-tuple", word.first, word.last);
                    break;
                }
            }
        }
    }

    pub(super) fn packed_local(&mut self, words: &[Word]) {
        let [binding, pattern, eq, init, rest @ ..] = words else {
            return;
        };
        if pattern.text != "(" || separate(&pattern.inside).len() < 3 || eq.text != "=" {
            return;
        }

        if init.text == "("
            && init.last > init.first
            && separate(&init.inside).len() >= 3
            && rest.first().is_some_and(|word| word.text == ";")
        {
            self.mark("packed-binding", binding.first, init.last);
        }

        if init.text == "match"
            && let Some(body) = rest
                .iter()
                .take_while(|word| word.text != ";")
                .find(|word| word.text == "{")
        {
            for arm in body.inside.windows(3) {
                if arm[0].text == "("
                    && arm[0].inside.len() == 1
                    && arm[1].text == "=>"
                    && arm[0].inside[0].text == arm[2].text
                {
                    self.mark("packed-binding", binding.first, body.last);
                    break;
                }
            }
        }
    }
}
