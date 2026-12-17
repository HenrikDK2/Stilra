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
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        self.skip();
        let found = self.text.get(self.at) == Some(&byte);
        self.at += usize::from(found);
        found
    }

    fn string(&mut self) -> Option<String> {
        self.skip();
        (self.text.get(self.at) == Some(&b'"')).then_some(())?;
        self.at += 1;
        let start = self.at;
        while *self.text.get(self.at)? != b'"' {
            self.at += if self.text[self.at] == b'\\' { 2 } else { 1 };
        }
        self.at += 1;
        Some(String::from_utf8_lossy(&self.text[start..self.at - 1]).into_owned())
    }

    fn leaf(&mut self) {
        self.out
            .insert(format!("{}:{}", self.family, self.path.join(".")));
    }

    fn value(&mut self) -> Option<()> {
        self.skip();
        match *self.text.get(self.at)? {
            b'{' => {
                self.at += 1;
                while !self.eat(b'}') {
                    self.eat(b',');
                    let key = self.string()?;
                    self.eat(b':');
                    self.path.push(key);
                    self.value()?;
                    self.path.pop();
                }
            }
            b'[' => {
                self.at += 1;
                while !self.eat(b']') {
                    self.eat(b',');
                    self.value()?;
                }
            }
            b'"' => {
                self.string()?;
                self.leaf();
            }
            _ => {
                while !matches!(self.text.get(self.at)?, b',' | b'}' | b']') {
                    self.at += 1;
                }
                self.leaf();
            }
        }
        Some(())
    }
}

/// Every scalar's path in `json` as `family:a.b.c`, sorted and unique. Arrays add no segment.
/// A malformed document yields what was read before the error.
pub fn leaf_paths(family: &str, json: &str) -> Vec<String> {
    let mut scan = Scan {
        text: json.as_bytes(),
        at: 0,
        family,
        path: Vec::new(),
        out: BTreeSet::new(),
    };
    let _ = scan.value();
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
    fn a_star_matches_exactly_one_segment() {
        assert!(matches("a.*.c", "a.b.c"));
        assert!(!matches("a.*.c", "a.c"));
        assert!(!matches("a.b", "a.b.c"));
    }
}
