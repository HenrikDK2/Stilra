//! Natural ordering and accent-insensitive filtering of native file names.

use std::{cmp::Ordering, ffi::OsStr, os::unix::ffi::OsStrExt};

/// Sorts ASCII digit runs by value, even when they exceed integer limits.
/// A byte-order tie breaker keeps the result deterministic.
pub fn natural_cmp(left: &OsStr, right: &OsStr) -> Ordering {
    let order = compare_bytes(left.as_bytes(), right.as_bytes());
    order.then_with(|| left.cmp(right))
}

fn compare_bytes(mut left: &[u8], mut right: &[u8]) -> Ordering {
    while let (Some(a), Some(b)) = (left.first(), right.first()) {
        let order = if a.is_ascii_digit() && b.is_ascii_digit() {
            let (left_digits, tail) = left.split_at(digit_count(left));
            left = tail;
            let (right_digits, tail) = right.split_at(digit_count(right));
            right = tail;
            let left_digits = number(left_digits);
            let right_digits = number(right_digits);
            left_digits
                .len()
                .cmp(&right_digits.len())
                .then_with(|| left_digits.cmp(right_digits))
        } else {
            let order = a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase());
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

fn digit_count(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(bytes.len())
}

fn number(digits: &[u8]) -> &[u8] {
    &digits[digits
        .iter()
        .position(|&byte| byte != b'0')
        .unwrap_or(digits.len())..]
}

/// Compiled case- and accent-insensitive substring query.
///
/// ```text
/// use stilra_os::filename::Filter;
/// assert!(Filter::new("CAFE").matches("Café receipts".as_ref()));
/// ```
pub struct Filter(String);

impl Filter {
    pub fn new(query: &str) -> Self {
        Self(fold(query))
    }

    pub fn matches(&self, name: &OsStr) -> bool {
        if self.0.is_empty() {
            return true;
        }

        if name.as_bytes().is_ascii() {
            return name
                .as_bytes()
                .windows(self.0.len())
                .any(|window| window.eq_ignore_ascii_case(self.0.as_bytes()));
        }

        fold(&name.to_string_lossy()).contains(&self.0)
    }
}

// Sorted fixed-size records: scalar as LE u32, followed by up to 12 UTF-8 bytes.
// `stilra-bench tables filename-fold` (Unicode 16.0 UCD): NFC(drop marks(NFD(case fold))) per
// scalar.
const FOLD: &[u8] = include_bytes!("filename-fold.bin");
const RECORD: usize = 16;

fn fold(text: &str) -> String {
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
        let code = u32::from_le_bytes(entry[..4].try_into().unwrap());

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
