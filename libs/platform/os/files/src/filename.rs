//! Lexical checks, natural ordering and accent-insensitive filtering of native file names.

use std::{
    cmp::Ordering,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Component, Path},
};

/// Checks that the entire name is one normal native path component.
/// This is lexical: NUL and other filesystem restrictions remain the caller's responsibility.
pub fn is_single_component(name: &OsStr) -> bool {
    matches!(Path::new(name).components().next(), Some(Component::Normal(part)) if part == name)
}

/// Sorts ASCII digit runs by value, even when they exceed integer limits.
/// A byte-order tie breaker keeps the result deterministic.
pub fn natural_cmp(left: &OsStr, right: &OsStr) -> Ordering {
    let order = compare_bytes(left.as_bytes(), right.as_bytes());
    order.then_with(|| left.cmp(right))
}

fn compare_bytes(mut left: &[u8], mut right: &[u8]) -> Ordering {
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        let order = if a.is_ascii_digit() && b.is_ascii_digit() {
            let (left_digits, tail) = number(left);
            left = tail;
            let (right_digits, tail) = number(right);
            right = tail;
            left_digits
                .len()
                .cmp(&right_digits.len())
                .then_with(|| left_digits.cmp(right_digits))
        } else {
            let order = if a == b {
                Ordering::Equal
            } else {
                a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
            };
            left = &left[1..];
            right = &right[1..];
            order
        };

        if order != Ordering::Equal {
            return order;
        }
    }

    left.len().cmp(&right.len())
}

// Skip padding before scanning the significant digits so each zero is visited once.
fn number(mut input: &[u8]) -> (&[u8], &[u8]) {
    while let [b'0', rest @ ..] = input {
        input = rest;
    }
    let digits = input
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(input.len());
    input.split_at(digits)
}

/// Compiled case- and accent-insensitive substring query.
///
/// ```text
/// use stilra_os_files::filename::Filter;
/// assert!(Filter::new("CAFE").matches("Café receipts".as_ref()));
/// ```
pub struct Filter(String);

impl Filter {
    pub fn new(query: &str) -> Self {
        Self(fold_for_search(query))
    }

    pub fn matches(&self, name: &OsStr) -> bool {
        if self.0.is_empty() {
            return true;
        }

        if name.as_bytes().is_ascii() {
            let query = self.0.as_bytes();
            // Reject most windows with one byte, even when names share a long prefix.
            let last = query.len() - 1;
            return name.as_bytes().windows(query.len()).any(|window| {
                window[last].eq_ignore_ascii_case(&query[last])
                    && window[..last].eq_ignore_ascii_case(&query[..last])
            });
        }

        fold_for_search(&name.to_string_lossy()).contains(&self.0)
    }
}

// Sorted fixed-size records: scalar as LE u32, followed by up to 12 UTF-8 bytes.
// `just tables filename-fold` (Unicode 16.0 UCD): NFC(drop marks(NFD(case fold))) per
// scalar.
const FOLD: &[u8] = include_bytes!("filename-fold.bin");
const RECORD: usize = 16;

/// Case and accent folding shared by local filters and recursive search.
pub fn fold_for_search(text: &str) -> String {
    let mut result = String::with_capacity(text.len());

    for ch in text.chars() {
        if ch.is_ascii() {
            result.push(ch.to_ascii_lowercase());
        } else if let Some(replacement) = replacement(ch) {
            result.push_str(replacement);
        } else {
            result.push(ch);
        }
    }

    result
}

fn replacement(ch: char) -> Option<&'static str> {
    let mut range = 0..FOLD.len() / RECORD;

    while range.start < range.end {
        let middle = range.start.midpoint(range.end);
        let entry = &FOLD[middle * RECORD..][..RECORD];
        let code = u32::from_le_bytes(entry[..4].try_into().expect("four bytes"));

        match code.cmp(&u32::from(ch)) {
            Ordering::Less => range.start = middle + 1,
            Ordering::Greater => range.end = middle,
            Ordering::Equal => {
                let bytes = entry[4..].split(|&byte| byte == 0).next()?;
                return std::str::from_utf8(bytes).ok();
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_handles_padding_runs_and_native_bytes() {
        let cases: &[(&[u8], &[u8])] = &[
            (b"a000", b"a0b"),
            (b"a0002", b"a2"),
            (b"a000b2", b"a0b10"),
            (b"file0009", b"File10"),
            (b"File9", b"file9"),
            (b"file9a", b"file9b"),
            (b"file9", b"file90"),
            (b"\xff9", b"\xff010"),
            (b"99999999999999999999", b"100000000000000000000"),
        ];
        for &(left, right) in cases {
            let (left, right) = (OsStr::from_bytes(left), OsStr::from_bytes(right));
            assert!(natural_cmp(left, right).is_lt());
            assert!(natural_cmp(right, left).is_gt());
            assert!(natural_cmp(left, left).is_eq());
        }
    }

    #[test]
    fn filtering_matches_folded_substrings() {
        for name in ["", "AAaAaAaB.JPG", "Café", "CAFE", "Straße", "A[b]"] {
            for query in [
                "",
                "a",
                "B",
                "aaaab",
                "aaaaax",
                "aaaabaaab",
                "JpG",
                "CAFÉ",
                "ss",
                "a{",
                "λ",
            ] {
                assert_eq!(
                    Filter::new(query).matches(OsStr::new(name)),
                    fold_for_search(name).contains(&fold_for_search(query)),
                    "{name:?} {query:?}"
                );
            }
        }
    }

    #[test]
    fn single_component_is_lexical_and_preserves_native_bytes() {
        let cases: &[(&[u8], bool)] = &[
            (b"report.txt", true),
            (b".hidden", true),
            (b"...", true),
            (b"a..b", true),
            (b"a\\b", true),
            (b" ", true),
            (b"a:drive", true),
            ("réport".as_bytes(), true),
            (b"report-\xff.txt", true),
            (b"a\0b", true),
            (b"", false),
            (b".", false),
            (b"..", false),
            (b"/", false),
            (b"/report", false),
            (b"//report", false),
            (b"./report", false),
            (b"../report", false),
            (b"report/", false),
            (b"report/.", false),
            (b"report/..", false),
            (b"report/inner", false),
            (b"report//inner", false),
        ];

        for &(name, expected) in cases {
            assert_eq!(
                is_single_component(OsStr::from_bytes(name)),
                expected,
                "{name:?}"
            );
        }
    }
}
