//! Reading the compositor's sources: which files, type arguments and the crate of a `Data`.

use std::path::Path;

/// The `src` directory of every other crate of the compositor's component.
pub(super) fn sibling_sources() -> Vec<String> {
    let component = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let found: Vec<String> = std::fs::read_dir(component)
        .unwrap()
        .map(|entry| entry.unwrap())
        // The portal programs are Wayland clients with user data of their own.
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name != "main" && !name.starts_with("portal") && entry.path().join("src").is_dir()
        })
        .map(|entry| format!("../{}/src", entry.file_name().to_string_lossy()))
        .collect();
    assert!(found.len() > 40, "found only {} crates", found.len());

    found
}

/// Every `.rs` file under `dir` of the crate.
pub(super) fn sources(dir: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut dirs = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join(dir)];

    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();

            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                found.push((path.display().to_string(), text));
            }
        }
    }

    found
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

/// The crate of the `Data` wrapper in `data`, as `file` names it: by path, else by import,
/// else the file's own. Empty when `data` is not wrapped.
pub(super) fn wrapper_crate(file: &str, text: &str, data: &str) -> String {
    if !normalize(data).starts_with("Data<") {
        return String::new();
    }

    let path = data.split('<').next().unwrap();
    let root = match path.split_once("::") {
        Some((root, _)) => Some(root.trim()),
        None => text.split("use ").skip(1).find_map(|item| {
            let (root, rest) = item.split(';').next()?.split_once("::")?;
            rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|word| word == "Data")
                .then_some(root)
        }),
    };

    match root {
        Some(root) if root.starts_with("wm_") => root.to_owned(),
        _ => match file.split_once("/../") {
            Some((_, sibling)) => {
                format!(
                    "wm_{}",
                    sibling.split('/').next().unwrap().replace('-', "_")
                )
            }
            None => "stilra_wm".to_owned(),
        },
    }
}
