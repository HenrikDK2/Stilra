//! Compiled-once patterns (regex-lite; no look-around or backreferences: scan those by hand).

pub use regex_lite::Regex;
use std::collections::HashMap;
use std::sync::Mutex;

/// The compiled `pattern`, built on first use. Invalid patterns are programmer errors.
pub fn re(pattern: &'static str) -> &'static Regex {
    static CACHE: Mutex<Option<HashMap<&'static str, &'static Regex>>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = cache.get_or_insert_with(HashMap::new);

    map.entry(pattern).or_insert_with(|| {
        Box::leak(Box::new(
            Regex::new(pattern).unwrap_or_else(|e| panic!("pattern {pattern}: {e}")),
        ))
    })
}

/// Matches of `pattern` in `text` not preceded by a character for which `bad` is true
/// (a hand-written negative look-behind).
pub fn find_unless_preceded<'t>(
    pattern: &'static Regex,
    text: &'t str,
    bad: impl Fn(char) -> bool,
) -> Vec<regex_lite::Match<'t>> {
    let mut found = Vec::new();
    let mut at = 0;

    while let Some(hit) = pattern.find_at(text, at) {
        let before = text[..hit.start()].chars().next_back();

        if before.is_some_and(&bad) {
            at = hit.start() + text[hit.start()..].chars().next().map_or(1, char::len_utf8);
        } else {
            at = hit.end().max(hit.start() + 1);
            found.push(hit);
        }

        if at > text.len() {
            break;
        }
    }

    found
}
