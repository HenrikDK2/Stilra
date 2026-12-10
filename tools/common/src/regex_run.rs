//! Backtracking matcher for `regex::Regex` (continuation passing; first match wins like Python).

use super::regex::{Caps, Flags, Item, Match, Node, Regex};

type Next<'a> = &'a mut dyn FnMut(&mut Matcher, usize) -> bool;

pub struct Matcher<'t> {
    text: &'t str,
    flags: Flags,
    caps: Caps,
}

pub fn run(re: &Regex, text: &str, pos: usize) -> Option<Match> {
    drive(re, text, pos, false)
}

pub fn run_full(re: &Regex, text: &str) -> bool {
    drive(re, text, 0, true).is_some()
}

fn drive(re: &Regex, text: &str, pos: usize, full: bool) -> Option<Match> {
    let mut matcher = Matcher {
        text,
        flags: re.flags,
        caps: vec![None; re.groups + 1],
    };

    let mut end = None;
    let found = matcher.node(&re.node, pos, &mut |_, p| {
        if full && p != text.len() {
            return false;
        }

        end = Some(p);

        true
    });

    if !found {
        return None;
    }

    matcher.caps[0] = Some((pos, end?));

    Some(Match { caps: matcher.caps })
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

impl Matcher<'_> {
    fn next(&self, pos: usize) -> Option<char> {
        self.text.get(pos..)?.chars().next()
    }

    fn prev(&self, pos: usize) -> Option<char> {
        self.text.get(..pos)?.chars().next_back()
    }

    fn same(&self, first: char, second: char) -> bool {
        first == second || self.flags.ignore_case && first.to_lowercase().eq(second.to_lowercase())
    }

    fn in_class(&self, items: &[Item], ch: char) -> bool {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let upper = ch.to_uppercase().next().unwrap_or(ch);

        items.iter().any(|item| match item {
            Item::Range(low, high) => {
                (*low..=*high).contains(&ch)
                    || self.flags.ignore_case
                        && ((*low..=*high).contains(&lower) || (*low..=*high).contains(&upper))
            }
            Item::Space(want) => ch.is_whitespace() == *want,
            Item::Word(want) => is_word(ch) == *want,
            Item::Digit(want) => ch.is_ascii_digit() == *want,
        })
    }

    fn step(&mut self, pos: usize, ok: impl Fn(&Self, char) -> bool, cont: Next) -> bool {
        match self.next(pos) {
            Some(ch) if ok(self, ch) => cont(self, pos + ch.len_utf8()),
            _ => false,
        }
    }

    fn at_line(&self, pos: usize, start: bool) -> bool {
        let multi = self.flags.multiline;

        if start {
            return pos == 0 || multi && self.prev(pos) == Some('\n');
        }

        pos == self.text.len()
            || self.next(pos) == Some('\n') && (multi || pos + 1 == self.text.len())
    }

    fn node(&mut self, tree: &Node, pos: usize, cont: Next) -> bool {
        match tree {
            Node::Char(ch) => self.step(pos, |m, x| m.same(*ch, x), cont),
            Node::Any => {
                let dot_all = self.flags.dot_all;
                self.step(pos, move |_, x| dot_all || x != '\n', cont)
            }
            Node::Class(items, negated) => {
                self.step(pos, |m, x| m.in_class(items, x) != *negated, cont)
            }
            Node::Line(start) => self.at_line(pos, *start) && cont(self, pos),
            Node::Text(start) => {
                (pos == if *start { 0 } else { self.text.len() }) && cont(self, pos)
            }
            Node::Word(want) => self.boundary(pos) == *want && cont(self, pos),
            Node::Group(inner, index) => self.group(inner, *index, pos, cont),
            Node::Look(inner, negated) => {
                let saved = self.caps.clone();
                let found = self.node(inner, pos, &mut |_, _| true);

                if *negated {
                    self.caps = saved;
                }

                found != *negated && cont(self, pos)
            }
            Node::Cat(parts) => self.seq(parts, pos, cont),
            Node::Alt(branches) => branches
                .iter()
                .any(|branch| self.node(branch, pos, &mut *cont)),
            Node::Repeat(..) => self.repeat(tree, 0, pos, cont),
            Node::Back(index) => self.back(*index, pos, cont),
        }
    }

    fn boundary(&self, pos: usize) -> bool {
        self.prev(pos).is_some_and(is_word) != self.next(pos).is_some_and(is_word)
    }

    fn group(&mut self, inner: &Node, index: Option<usize>, pos: usize, cont: Next) -> bool {
        let Some(slot) = index else {
            return self.node(inner, pos, cont);
        };

        self.node(inner, pos, &mut |m, p| {
            let before = m.caps[slot];
            m.caps[slot] = Some((pos, p));

            if cont(m, p) {
                return true;
            }

            m.caps[slot] = before;

            false
        })
    }

    fn back(&mut self, index: usize, pos: usize, cont: Next) -> bool {
        let Some(Some((from, to))) = self.caps.get(index).copied() else {
            return false;
        };

        let want: Vec<char> = self.text[from..to].chars().collect();
        let mut at = pos;

        for ch in want {
            match self.next(at) {
                Some(x) if self.same(ch, x) => at += x.len_utf8(),
                _ => return false,
            }
        }

        cont(self, at)
    }

    fn seq(&mut self, parts: &[Node], pos: usize, cont: Next) -> bool {
        match parts.split_first() {
            None => cont(self, pos),
            Some((first, rest)) => self.node(first, pos, &mut |m, p| m.seq(rest, p, &mut *cont)),
        }
    }

    fn repeat(&mut self, rep: &Node, done: usize, pos: usize, cont: Next) -> bool {
        let Node::Repeat(inner, min, max, lazy) = rep else {
            return false;
        };

        if *lazy && done >= *min && cont(self, pos) {
            return true;
        }

        let more = done < *max
            && self.node(inner, pos, &mut |m, p| {
                if p == pos && done >= *min {
                    return false;
                }

                m.repeat(rep, done + 1, p, &mut *cont)
            });

        more || !*lazy && done >= *min && cont(self, pos)
    }
}

pub fn class_escape(letter: char) -> Item {
    match letter {
        's' => Item::Space(true),
        'S' => Item::Space(false),
        'w' => Item::Word(true),
        'W' => Item::Word(false),
        'd' => Item::Digit(true),
        _ => Item::Digit(false),
    }
}

pub fn literal_escape(letter: char) -> char {
    match letter {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        other => other,
    }
}
