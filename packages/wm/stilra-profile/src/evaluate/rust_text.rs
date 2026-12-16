//! Source scanning for the span-map checks: `fn NAME` declarations and `const NAME: u64`
//! declarations in a file or its parent modules.

use std::fs;
use std::path::{Path, PathBuf};

/// A word character: alphanumeric or `_`.
pub(super) fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// True when `text` declares `fn NAME` as a whole word.
pub(super) fn has_fn(text: &str, name: &str) -> bool {
    declares(text, "fn", name)
}

/// True when `text` declares `const NAME` as a whole word.
fn has_const(text: &str, name: &str) -> bool {
    declares(text, "const", name)
}

fn declares(text: &str, keyword: &str, name: &str) -> bool {
    text.split(|character: char| !is_word(character))
        .zip(text.split(|character: char| !is_word(character)).skip(1))
        .any(|(word, next)| word == keyword && next == name)
}

/// `file`, then the files of its parent modules (`dir.rs` or `dir/mod.rs`).
fn module_chain(root: &Path, file: &Path) -> Vec<PathBuf> {
    let mut chain = vec![file.to_path_buf()];
    let mut directory = file.parent();

    while let Some(current) = directory {
        if current == root {
            break;
        }

        // The crate root is the parent module of `src/*.rs`.
        if current.file_name().is_some_and(|name| name == "src") {
            let roots = [current.join("lib.rs"), current.join("main.rs")];
            chain.extend(
                roots
                    .into_iter()
                    .filter(|root| root.exists() && root != file),
            );
            break;
        }

        for candidate in [current.with_extension("rs"), current.join("mod.rs")] {
            if candidate.exists() {
                chain.push(candidate);
            }
        }

        directory = current.parent();
    }

    chain
}

/// True when `name` is declared as a constant in `file` or one of its parent modules.
pub(super) fn has_const_in(root: &Path, name: &str, file: &Path) -> bool {
    module_chain(root, file)
        .iter()
        .filter_map(|candidate| fs::read_to_string(candidate).ok())
        .any(|text| has_const(&text, name))
}

#[test]
fn scanners_match_whole_words() {
    assert!(has_fn("pub fn copy_damage(", "copy_damage"));
    assert!(!has_fn("fn copy_damage_rows(", "copy_damage"));
    assert!(!has_fn("defn copy(", "copy"));
    assert!(has_const("const A: u64 = 1;", "A"));
    assert!(!has_const("const AB: u64 = 1;", "A"));
}
