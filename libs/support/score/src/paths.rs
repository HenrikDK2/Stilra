//! Gauge key matching and the leaf paths of a JSON document, for the "no gauge goes unscored" tests.

use std::collections::BTreeSet;

/// `pattern` matches `key` when every dot-separated segment is equal or the pattern's is `*`.
pub(crate) fn matches(pattern: &str, key: &str) -> bool {
    let (mut want, mut have) = (pattern.split('.'), key.split('.'));
    loop {
        match (want.next(), have.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if a == "*" || a == b => {}
            _ => return false,
        }
    }
}

struct Scan<'a> {
    text: &'a [u8],
    at: usize,
    family: &'a str,
    path: Vec<String>,
    out: BTreeSet<String>,
}

impl Scan<'_> {
    fn skip(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.skip();
        let found = self.text.get(self.at) == Some(&byte);
        self.at += usize::from(found);
        found
    }

    fn hex(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        self.at += 4;
        digits
            .iter()
            .try_fold(0, |n, b| Some(n * 16 + char::from(*b).to_digit(16)?))
    }

    fn string(&mut self) -> Option<String> {
        self.eat(b'"').then_some(())?;
        let mut bytes = Vec::new();
        loop {
            let b = *self.text.get(self.at)?;
            self.at += 1;
            match b {
                b'"' => return String::from_utf8(bytes).ok(),
                0..=31 => return None,
                b'\\' => {
                    let escape = *self.text.get(self.at)?;
                    self.at += 1;
                    match escape {
                        b'u' => {
                            let mut code = self.hex()?;
                            if (0xd800..=0xdbff).contains(&code) {
                                (self.text.get(self.at..self.at + 2)? == b"\\u").then_some(())?;
                                self.at += 2;
                                let low = self.hex()?;
                                (0xdc00..=0xdfff).contains(&low).then_some(())?;
                                code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
                            }

                            bytes.extend_from_slice(
                                char::from_u32(code)?.encode_utf8(&mut [0; 4]).as_bytes(),
                            );
                        }
                        b'"' | b'/' | b'\\' => bytes.push(escape),
                        b'b' => bytes.push(8),
                        b'f' => bytes.push(12),
                        b'n' => bytes.push(10),
                        b'r' => bytes.push(13),
                        b't' => bytes.push(9),
                        _ => return None,
                    }
                }
                _ => bytes.push(b),
            }
        }
    }

    fn digits(&mut self) -> Option<()> {
        let start = self.at;
        while self.text.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        (start != self.at).then_some(())
    }

    fn scalar(&mut self) -> Option<()> {
        for literal in ["true", "false", "null"] {
            if self.text[self.at..].starts_with(literal.as_bytes()) {
                self.at += literal.len();
                return Some(());
            }
        }

        self.at += usize::from(self.text.get(self.at) == Some(&b'-'));
        if self.text.get(self.at) == Some(&b'0') {
            self.at += 1;
        } else {
            self.digits()?;
        }

        if self.text.get(self.at) == Some(&b'.') {
            self.at += 1;
            self.digits()?;
        }

        if matches!(self.text.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            self.at += usize::from(matches!(self.text.get(self.at), Some(b'+' | b'-')));
            self.digits()?;
        }
        Some(())
    }

    fn leaf(&mut self) {
        self.out
            .insert(format!("{}:{}", self.family, self.path.join(".")));
    }

    fn value(&mut self, depth: usize) -> Option<()> {
        self.skip();
        match *self.text.get(self.at)? {
            open @ (b'{' | b'[') => {
                if depth >= 128 {
                    return None;
                }

                self.at += 1;
                let object = open == b'{';
                let close = if object { b'}' } else { b']' };
                if self.eat(close) {
                    return Some(());
                }

                loop {
                    if object {
                        let key = self.string()?;
                        self.eat(b':').then_some(())?;
                        self.path.push(key);
                    }

                    self.value(depth + 1)?;
                    if object {
                        self.path.pop();
                    }
                    if self.eat(close) {
                        break;
                    }

                    self.eat(b',').then_some(())?;
                }
            }
            b'"' => {
                self.string()?;
                self.leaf();
            }
            _ => {
                self.scalar()?;
                self.leaf();
            }
        }
        Some(())
    }
}

/// Every scalar's path in `json` as `family:a.b.c`, sorted and unique. Arrays add no segment.
/// Invalid or excessively nested output yields one unscored diagnostic.
pub fn leaf_paths(family: &str, json: &str) -> Vec<String> {
    let mut scan = Scan {
        text: json.as_bytes(),
        at: 0,
        family,
        path: Vec::new(),
        out: BTreeSet::new(),
    };
    let valid = scan.value(0).is_some();
    scan.skip();
    if !valid || scan.at != scan.text.len() {
        return vec!["<invalid JSON>".into()];
    }
    scan.out.into_iter().collect()
}

/// The keys among `keys` that neither an area scores nor the info list explains.
pub fn unscored<'a>(keys: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    keys.into_iter()
        .filter(|key| crate::classify(key).is_none() && !crate::is_info(key))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_flatten_objects_and_arrays_into_dotted_paths() {
        let paths = leaf_paths(
            "profiler",
            r#"{"a":{"b":1,"c":"x\"y"},"rows":[{"n":1,"p":null},{"n":2}],"e":{},"t":true}"#,
        );
        assert_eq!(
            paths,
            [
                "profiler:a.b",
                "profiler:a.c",
                "profiler:rows.n",
                "profiler:rows.p",
                "profiler:t"
            ]
        );
    }

    #[test]
    fn damaged_output_never_yields_partial_coverage() {
        for text in [
            r#"{"a":1,"b":,"unknown":2}"#,
            r#"{"a":1 "unknown":2}"#,
            r#"{"a":"\q"}"#,
            r#"{"a":01}"#,
            "[] trailing",
            "[1,]",
        ] {
            let paths = leaf_paths("test", text);
            assert_eq!(
                unscored(paths.iter().map(String::as_str)),
                ["<invalid JSON>"],
                "{text}"
            );
        }

        assert_eq!(leaf_paths("test", r#"{"\u0061":1}"#), ["test:a"]);
    }
    #[test]
    fn a_star_matches_exactly_one_segment() {
        assert!(matches("a.*.c", "a.b.c"));
        assert!(!matches("a.*.c", "a.c"));
        assert!(!matches("a.b", "a.b.c"));
    }
}
