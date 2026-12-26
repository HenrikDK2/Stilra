//! Tiny pattern matcher for source scans (no regex crate): literals, whitespace runs, one
//! quoted capture, word boundary. Enough for the macro and attribute shapes the checks look for.

use std::path::Path;

pub enum Tok {
    /// Exact text.
    Lit(&'static str),
    /// Zero or more whitespace characters.
    Space,
    /// A `"..."` string without quotes or newlines inside, non-empty; captured.
    Quoted,
    /// Next character is not an identifier character (or end of text).
    WordEnd,
}

/// Match `pattern` at the start of `text`; the capture when it matches (empty if none).
pub fn match_at<'a>(text: &'a str, pattern: &[Tok]) -> Option<&'a str> {
    let mut rest = text;
    let mut capture = "";

    for tok in pattern {
        match tok {
            Tok::Lit(lit) => rest = rest.strip_prefix(lit)?,
            Tok::Space => rest = rest.trim_start(),
            Tok::WordEnd => {
                if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
                    return None;
                }
            }
            Tok::Quoted => {
                let body = rest.strip_prefix('"')?;
                let end = body.find(['"', '\n'])?;

                if end == 0 || !body[end..].starts_with('"') {
                    return None;
                }

                capture = &body[..end];
                rest = &body[end + 1..];
            }
        }
    }

    Some(capture)
}

/// Every capture of `pattern` at positions where `first` (the pattern's leading literal) occurs.
pub fn find_all<'a>(text: &'a str, first: &str, pattern: &[Tok]) -> Vec<&'a str> {
    text.match_indices(first)
        .filter_map(|(at, _)| match_at(&text[at..], pattern))
        .collect()
}

pub fn any(text: &str, first: &str, pattern: &[Tok]) -> bool {
    text.match_indices(first)
        .any(|(at, _)| match_at(&text[at..], pattern).is_some())
}

/// Every file under `dir` (recursive, sorted) with the given extension.
pub fn files_with_extension(dir: &Path, extension: &str) -> crate::Result<Vec<std::path::PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];

    while let Some(current) = pending.pop() {
        let error = |e| format!("{}: {e}", current.display());
        let entries = std::fs::read_dir(&current).map_err(error)?;

        for entry in entries {
            let entry = entry.map_err(error)?;
            let path = entry.path();
            let kind = entry
                .file_type()
                .map_err(|e| format!("{}: {e}", path.display()))?;

            if kind.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|e| e == extension) {
                found.push(path);
            }
        }
    }

    found.sort_unstable();

    Ok(found)
}
