//! Statements separated by a semicolon or a control-flow block at this depth.
use super::{Reader, Word};

fn steps(words: &[Word]) -> Vec<&[Word]> {
    let mut result = Vec::new();
    let mut start = 0;
    for (index, word) in words.iter().enumerate() {
        let next = words.get(index + 1).map(|w| w.text.as_str());
        let control = matches!(
            words[start].text.as_str(),
            "if" | "while" | "loop" | "for" | "match" | "unsafe" | "{"
        );
        if word.text == ";"
            || (control
                && word.text == "{"
                && !matches!(next, Some("else" | ";" | "." | "?" | "{" | ",")))
        {
            result.push(&words[start..=index]);
            start = index + 1;
        }
    }

    if start < words.len() {
        result.push(&words[start..]);
    }
    result
}

fn end(step: &[Word]) -> usize {
    step.last().map_or(0, |w| w.last)
}

fn guard(step: &[Word]) -> bool {
    let has_else = step.iter().any(|w| w.text == "else");
    let short = end(step) <= step[0].first + 2;
    short && (step[0].text == "if" && !has_else || step[0].text == "let" && has_else)
}

fn block(step: &[Word]) -> bool {
    let first = step[0].first;
    if end(step) <= first {
        return false;
    }

    match step[0].text.as_str() {
        "if" | "while" | "match" | "loop" | "for" | "unsafe" | "{" => true,
        "let" => {
            step.iter().any(|w| w.text == "else")
                || end(step) >= first + 5
                    && step
                        .iter()
                        .any(|w| matches!(w.text.as_str(), "match" | "if" | "loop" | "unsafe"))
        }
        _ => false,
    }
}

fn binding(step: &[Word]) -> Option<&str> {
    match step {
        [keyword, name, eq, ..] if keyword.text == "let" && eq.text == "=" => Some(&name.text),
        _ => None,
    }
}

fn continues(before: &&[Word], after: &&[Word]) -> bool {
    let Some(name) = binding(before) else {
        return false;
    };
    if binding(after) != Some(name) {
        return false;
    }

    matches!(after, [_,_,_,receiver,dot,method,args,..] if receiver.text==name && dot.text=="." && args.text=="("
        && !matches!(method.text.as_str(),"as_ref"|"as_mut"|"as_deref"|"borrow")
        && !after[6..].iter().any(|word|word.inside.iter().any(|w|w.text==name)))
}

impl Reader<'_> {
    fn run(&mut self, sequence: &[&[Word]]) {
        if sequence.len() <= 12 {
            return;
        }

        let first = sequence[0][0].first;
        let last = end(sequence[sequence.len() - 1]);
        if last < first || self.edited.range(first..=last).count() * 2 < last - first + 1 {
            return;
        }

        let mut counts = std::collections::BTreeMap::new();
        for step in sequence {
            if step[0].text != "let" {
                let count = counts.entry(&step[0].text).or_insert(0);
                *count += 1;
                if *count * 4 >= sequence.len() * 3 {
                    return;
                }
            }
        }

        self.mark("long-run", first, last);
    }

    pub(super) fn steps(&mut self, words: &[Word]) {
        let statements = steps(words);
        for chain in statements.chunk_by(continues) {
            if chain.len() >= 3 {
                self.mark(
                    "split-chain",
                    chain[0][0].first,
                    end(chain[chain.len() - 1]),
                );
            }
        }

        let mut start = 0;
        for (index, pair) in statements.windows(2).enumerate() {
            let from = end(pair[0]);
            let to = pair[1][0].first;
            if to <= from {
                continue;
            }

            let result = index + 2 == statements.len()
                && end(pair[1]) == to
                && pair[1].last().is_some_and(|tail| tail.text != ";");
            let separated = self.source[from..to - 1]
                .iter()
                .any(|line| line.trim().is_empty());
            let gap =
                !separated && !result && block(pair[0]) && !(guard(pair[0]) && guard(pair[1]));
            if gap {
                self.mark("block-gap", from, to);
            }

            if gap || separated || to > from + 1 {
                self.run(&statements[start..=index]);
                start = index + 1;
            }
        }

        self.run(&statements[start..]);
    }
}
