//! Reads request handlers and their user data types from source text.

use super::Handler;

pub(super) fn scan(file: &str, text: &str, found: &mut Vec<Handler>) {
    for (at, _) in text.match_indices("requests!(") {
        // `manager_requests!` and similar wrap a hand-written `Dispatch`, scanned below.
        let prefix = &text[..at];
        let before_macro = prefix.strip_suffix("tracked_").unwrap_or(prefix);
        if before_macro.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }

        let args = &text[at + "requests!(".len()..];
        let (interface, rest) = split_top(args);

        // Skip the shorthand and tracked wrappers forwarding their arguments.
        if interface == "$interface" || interface.starts_with("$(") {
            continue;
        }

        let data = if rest.trim_start().starts_with(')') {
            "Data<()>".to_owned()
        } else {
            split_top(rest.trim_start().trim_start_matches(',')).0
        };

        if data.starts_with('$') {
            continue;
        }

        found.push(handler(file, interface, data, "", false));
    }

    for (at, _) in text.match_indices("impl Dispatch<") {
        let args = &text[at + "impl Dispatch<".len()..];
        let (interface, rest) = split_top(args);
        let (data, _) = split_top(rest.trim_start().trim_start_matches(','));
        let end = text[at + 1..]
            .find("\nimpl ")
            .map_or(text.len(), |n| at + 1 + n);
        found.push(handler(file, interface, data, &text[at..end], true));
    }
}

fn handler(file: &str, interface: String, data: String, body: &str, manual: bool) -> Handler {
    Handler {
        file: file.to_owned(),
        interface,
        data: normalize(&data),
        body: body.to_owned(),
        manual,
    }
}

/// The argument up to the first top-level `,`, `>` or `)`, and the rest from there.
pub(super) fn split_top(text: &str) -> (String, &str) {
    let mut depth = 0_i32;

    for (i, c) in text.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' if depth > 0 => depth -= 1,
            ',' | '>' | ')' if depth == 0 => return (text[..i].trim().to_owned(), &text[i..]),
            _ => {}
        }
    }

    (text.trim().to_owned(), "")
}

/// Drops whitespace and lowercase module paths: `wl_surface::WlSurface` → `WlSurface`.
pub(super) fn normalize(data: &str) -> String {
    let compact: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    let separator = |c: char| !(c.is_alphanumeric() || c == '_' || c == ':');
    let mut out = String::new();

    for segment in compact.split_inclusive(separator) {
        let (word, tail) = segment.split_at(segment.find(separator).unwrap_or(segment.len()));
        out.push_str(word.rsplit("::").next().unwrap_or(word));
        out.push_str(tail);
    }

    out
}
