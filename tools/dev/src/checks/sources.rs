//! Working-tree source discovery shared by the readability and style checks.

use std::io::{BufRead, BufReader};
use std::path::Path;

const PYTHON_SHEBANGS: &[&str] = &["#!/usr/bin/env python", "#!/usr/bin/env -S python"];

fn has_python_shebang(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };

    let mut first = Vec::new();

    BufReader::new(file).read_until(b'\n', &mut first).is_ok()
        && PYTHON_SHEBANGS
            .iter()
            .any(|shebang| first.starts_with(shebang.as_bytes()))
}

/// Rust and Python sources among `names` (the same working tree as lint, including new,
/// untracked files): `.rs`, `.py`, and extensionless scripts under `tools/scripts/` with a Python
/// shebang. Names keep their order.
pub fn source_files(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|name| {
            let path = Path::new(name);

            if !path.is_file() {
                return false;
            }

            match path.extension().and_then(|e| e.to_str()) {
                Some("rs" | "py") => true,
                Some(_) => false,
                None => name.starts_with("tools/scripts/") && has_python_shebang(path),
            }
        })
        .cloned()
        .collect()
}
