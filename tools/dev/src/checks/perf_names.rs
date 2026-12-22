//! Hand-written matchers for the name patterns of `perf_scan::Scan::names`; they run on every
//! line inside a loop, where a regex engine is the dominant cost. Each returns `(column, name)`
//! pairs exactly like the regex it replaces (non-overlapping, leftmost first).

const OPS: &[u8] = b"-+*/%|&^";
const METHODS: [&str; 13] = [
    "push", "push_str", "clear", "insert", "pop", "remove", "truncate", "extend", "next", "take",
    "set", "swap", "retain",
];

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn run_char(byte: u8) -> bool {
    word(byte) || byte == b'.'
}

/// Start of the name that ends at `end`: the first `[A-Za-z_]` of the `[\w.]` run before `end`
/// at or after `min`.
fn name_start(bytes: &[u8], end: usize, min: usize) -> Option<usize> {
    let mut from = end;
    while from > min && run_char(bytes[from - 1]) {
        from -= 1;
    }
    (from..end).find(|&i| bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
}

const KEYWORDS: [&str; 12] = [
    "mut", "ref", "in", "let", "if", "else", "as", "move", "self", "true", "false", "return",
];

/// Lowercase identifiers of a pattern or parameter list.
pub fn idents(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let mut names = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && word(bytes[i]) {
            i += 1;
        }
        let name = &text[start..i];
        if (bytes[start].is_ascii_lowercase() || bytes[start] == b'_') && !KEYWORDS.contains(&name)
        {
            names.push(name.to_string());
        }
    }
    names
}

/// `([A-Za-z_][\w.]*)\s*(?:[-+*/%|&^]|<<|>>)?=[^=>]`
pub fn assigned(line: &str) -> Vec<(usize, &str)> {
    let bytes = line.as_bytes();
    let (mut found, mut min) = (Vec::new(), 0);
    for eq in memchr_all(bytes, b'=') {
        if eq < min {
            continue;
        }
        let Some(next) = line[eq + 1..].chars().next() else {
            continue;
        };
        if next == '=' || next == '>' {
            continue;
        }
        let mut ends = Vec::with_capacity(2);
        if eq >= 1 && OPS.contains(&bytes[eq - 1]) {
            ends.push(eq - 1);
        } else if eq >= 2 && (&bytes[eq - 2..eq] == b"<<" || &bytes[eq - 2..eq] == b">>") {
            ends.push(eq - 2);
        }
        ends.push(eq);
        for mut end in ends {
            while end > min && bytes[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            if end == 0 || !run_char(bytes[end - 1]) {
                continue;
            }
            if let Some(start) = name_start(bytes, end, min) {
                found.push((start, &line[start..end]));
                min = eq + 1 + next.len_utf8();
                break;
            }
        }
    }
    found
}

/// `&mut\s+([A-Za-z_][\w.]*)`
pub fn borrowed(line: &str) -> Vec<(usize, &str)> {
    let bytes = line.as_bytes();
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(k) = line[at..].find("&mut").map(|k| k + at) {
        let mut i = k + 4;
        let spaces = i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i > spaces && i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
            let start = i;
            while i < bytes.len() && run_char(bytes[i]) {
                i += 1;
            }
            found.push((k, &line[start..i]));
            at = i;
        } else {
            at = k + 1;
        }
    }
    found
}

/// `([A-Za-z_][\w.]*)\.(?:push|push_str|clear|...|swap)\(`
pub fn mutated(line: &str) -> Vec<(usize, &str)> {
    let bytes = line.as_bytes();
    let (mut found, mut min) = (Vec::new(), 0);
    for dot in memchr_all(bytes, b'.') {
        if dot < min {
            continue;
        }
        let tail = &bytes[dot + 1..];
        let len = tail.iter().take_while(|&&b| word(b)).count();
        if len == 0
            || tail.get(len) != Some(&b'(')
            || !METHODS.contains(&&line[dot + 1..dot + 1 + len])
        {
            continue;
        }
        if let Some(start) = name_start(bytes, dot, min) {
            found.push((start, &line[start..dot]));
            min = dot + len + 2;
        }
    }
    found
}

/// A linear search call: `recv.contains(` or `recv.iter().find|position|any(`.
pub struct Call<'a> {
    pub col: usize,
    pub receiver: &'a str,
    pub contains: bool,
    /// Offset just after the opening parenthesis of the searching call.
    pub tail: usize,
}

/// `([A-Za-z_][\w.]*)\.(contains\(|iter\(\)\s*\.(?:find|position|any)\()`, all matches.
pub fn calls(text: &str) -> Vec<Call<'_>> {
    let bytes = text.as_bytes();
    let (mut found, mut min) = (Vec::new(), 0);
    for dot in memchr_all(bytes, b'.') {
        if dot < min {
            continue;
        }
        let rest = &text[dot + 1..];
        let (contains, tail) = if rest.starts_with("contains(") {
            (true, dot + 10)
        } else if let Some(after) = rest.strip_prefix("iter()") {
            let trimmed = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
            let Some(call) = trimmed.strip_prefix('.') else {
                continue;
            };
            let Some(len) = ["find(", "position(", "any("]
                .iter()
                .find(|m| call.starts_with(**m))
                .map(|m| m.len())
            else {
                continue;
            };
            (false, text.len() - call.len() + len)
        } else {
            continue;
        };
        if let Some(start) = name_start(bytes, dot, min) {
            found.push(Call {
                col: start,
                receiver: &text[start..dot],
                contains,
                tail,
            });
            min = tail;
        }
    }
    found
}

/// `\blet\s+([^=;]+?)\s*(?::[^=]*)?=`, all matches: the column of `let` and the lazy group.
pub fn bindings(line: &str) -> Vec<(usize, &str)> {
    let bytes = line.as_bytes();
    let (mut found, mut min) = (Vec::new(), 0);
    for (at, _) in line.match_indices("let") {
        if at < min || (at > 0 && word(bytes[at - 1])) {
            continue;
        }
        let space = at + 3;
        let mut ws_end = space;
        while ws_end < bytes.len() && bytes[ws_end].is_ascii_whitespace() {
            ws_end += 1;
        }
        // Greedy `\s+` first; fewer spaces only when that fails.
        let hit = (space + 1..=ws_end)
            .rev()
            .find_map(|start| group(line, start));
        if let Some((start, end, eq)) = hit {
            found.push((at, &line[start..end]));
            min = eq + 1;
        }
    }
    found
}

/// The lazy group starting at `start`: (start, end, offset of the closing `=`).
fn group(line: &str, start: usize) -> Option<(usize, usize, usize)> {
    let bytes = line.as_bytes();
    let mut end = start;
    while end < bytes.len() {
        if matches!(bytes[end], b'=' | b';') {
            return None;
        }
        end += 1;
        let mut r = end;
        while r < bytes.len() && bytes[r].is_ascii_whitespace() {
            r += 1;
        }
        match bytes.get(r) {
            Some(b'=') => return Some((start, end, r)),
            Some(b':') => {
                if let Some(k) = line[r + 1..].find('=') {
                    return Some((start, end, r + 1 + k));
                }
            }
            _ => {}
        }
    }
    None
}

fn memchr_all(bytes: &[u8], needle: u8) -> impl Iterator<Item = usize> + '_ {
    bytes
        .iter()
        .enumerate()
        .filter(move |&(_, &b)| b == needle)
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests;
