//! Hand-written matchers for the declaration patterns of `perf_decl`, which run on every line
//! with a `let` or a `:`; they return exactly what the regexes in the tests return.

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn lower(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte == b'_'
}

fn skip_space(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && bytes[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

fn ident_at(bytes: &[u8], at: usize) -> Option<usize> {
    if !bytes.get(at).copied().is_some_and(lower) {
        return None;
    }
    Some(at + bytes[at..].iter().take_while(|&&b| word(b)).count())
}

/// `\blet\s+(?:mut\s+)?([a-z_]\w*)\s*(:[^=]*)?(?:=(.*))?`: the name, the annotation after its
/// `:` and the initializer after its `=`.
pub fn let_decl(line: &str) -> Option<(&str, Option<&str>, Option<&str>)> {
    let bytes = line.as_bytes();
    for (i, _) in line.match_indices("let") {
        if i > 0 && word(bytes[i - 1]) {
            continue;
        }
        let head = skip_space(bytes, i + 3);
        if head == i + 3 {
            continue;
        }
        let after_mut = line[head..]
            .starts_with("mut")
            .then(|| skip_space(bytes, head + 3))
            .filter(|&k| k > head + 3);
        let Some((start, end)) = after_mut
            .and_then(|k| ident_at(bytes, k).map(|e| (k, e)))
            .or_else(|| ident_at(bytes, head).map(|e| (head, e)))
        else {
            continue;
        };
        let at = skip_space(bytes, end);
        let (annotation, at) = if bytes.get(at) == Some(&b':') {
            let stop = line[at + 1..].find('=').map_or(line.len(), |k| at + 1 + k);
            (Some(&line[at + 1..stop]), stop)
        } else {
            (None, at)
        };
        let init = (bytes.get(at) == Some(&b'=')).then(|| &line[at + 1..]);
        return Some((&line[start..end], annotation, init));
    }
    None
}

/// `\b([a-z_]\w*)\s*:(?:[^:]|$)`, all matches: the name and the offset the regex code slices from
/// (the last byte of the match).
pub fn typed_names(line: &str) -> Vec<(&str, usize)> {
    let bytes = line.as_bytes();
    let (mut found, mut min) = (Vec::new(), 0);
    for colon in (0..bytes.len()).filter(|&i| bytes[i] == b':') {
        if colon < min {
            continue;
        }
        let next = line.get(colon + 1..).and_then(|rest| rest.chars().next());
        if next == Some(':') {
            continue;
        }
        let mut end = colon;
        while end > min && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        let mut start = end;
        while start > 0 && word(bytes[start - 1]) {
            start -= 1;
        }
        if start < min || start == end || !lower(bytes[start]) {
            continue;
        }
        let after = colon + 1 + next.map_or(0, char::len_utf8);
        found.push((&line[start..end], after - 1));
        min = after;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::perf_scan::re;

    #[test]
    fn matchers_agree_with_the_regexes() {
        let lines = [
            "let a = 1;",
            "let mut v: Vec<u32> = Vec::new();",
            "let mut = 5;",
            "let mutable = 5;",
            "let (a, b) = x; let c = 2",
            "xlet a = 1; let  b : u8",
            "let a:b=c=d",
            "let a: Vec<(u8, u8)>",
            "let mut  x",
            "let",
            "let _unused: i32;",
            "fn f(a: u32, b : &[u8], c:Vec<u8>) -> Vec<u8> { std::mem::take(&mut a) }",
            "a:b:c d::e f: g: h:",
            "a:b: c",
            "x ::y z:: w:",
            "Foo: bar, _x :\ty",
            "a: é b:é c:",
        ];
        let mut all: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() && !path.ends_with(".target") {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    all.extend(text.lines().map(str::to_string));
                }
            }
        }
        for line in all.iter().map(String::as_str) {
            let regex = re!(r"\blet\s+(?:mut\s+)?([a-z_]\w*)\s*(:[^=]*)?(?:=(.*))?").captures(line);
            let regex = regex.map(|c| {
                (
                    c[1].to_string(),
                    c.get(2).map(|m| m.as_str()[1..].to_string()),
                    c.get(3).map(|m| m.as_str().to_string()),
                )
            });
            let manual = let_decl(line)
                .map(|(n, a, i)| (n.to_string(), a.map(str::to_string), i.map(str::to_string)));
            assert_eq!(regex, manual, "{line}");
            let regex: Vec<(String, usize)> = re!(r"\b([a-z_]\w*)\s*:(?:[^:]|$)")
                .captures_iter(line)
                .map(|c| (c[1].to_string(), c.get(0).map_or(0, |m| m.end() - 1)))
                .collect();
            let manual: Vec<(String, usize)> = typed_names(line)
                .into_iter()
                .map(|(n, at)| (n.to_string(), at))
                .collect();
            assert_eq!(regex, manual, "{line}");
        }
    }
}
