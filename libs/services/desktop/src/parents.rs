//! MIME parent types from the shared MIME database's `subclasses` files.

use super::dirs;
use std::{collections::HashMap, fs, path::PathBuf};

const PLAIN: &str = "text/plain";
const OCTET_STREAM: &str = "application/octet-stream";

/// The `sub-class-of` relation of the installed MIME database.
///
/// The shared-mime-info specification (section "Subclassing") makes every `text/*`
/// type a subclass of `text/plain` and every non-`inode/*` type a subclass of
/// `application/octet-stream`; both rules are implicit here. The MIME applications
/// specification consults types from most to least specific, so [`MimeParents::chain`]
/// lists a type followed by its ancestors in that order.
///
/// ```
/// use stilra_desktop::MimeParents;
///
/// let parents = MimeParents::parse("text/x-nix text/plain\n");
///
/// assert_eq!(
///     parents.chain("text/x-nix"),
///     ["text/x-nix", "text/plain", "application/octet-stream"]
/// );
/// ```
#[derive(Default)]
pub struct MimeParents {
    parents: HashMap<String, Vec<String>>,
}

impl MimeParents {
    /// Reads `mime/subclasses` from the XDG data directories.
    pub fn installed() -> Self {
        Self::from_dirs(&dirs::mime_dirs())
    }

    /// Reads `subclasses` below each of `dirs`, highest priority first.
    pub fn from_dirs(dirs: &[PathBuf]) -> Self {
        let mut parents = Self::default();

        for dir in dirs {
            if let Ok(text) = fs::read_to_string(dir.join("subclasses")) {
                parents.add(&text);
            }
        }

        parents
    }

    /// Parses `subclasses` text: `type parent` lines. Malformed lines are ignored.
    pub fn parse(text: &str) -> Self {
        let mut parents = Self::default();
        parents.add(text);

        parents
    }

    fn add(&mut self, text: &str) {
        for line in text.lines() {
            let mut words = line.split_whitespace();

            let (Some(mime), Some(parent), None) = (words.next(), words.next(), words.next())
            else {
                continue;
            };
            let list = self.parents.entry(mime.to_owned()).or_default();

            if !list.iter().any(|known| known == parent) {
                list.push(parent.to_owned());
            }
        }
    }

    /// `mime` followed by its ancestors, nearest first, each type once.
    ///
    /// Explicit parents come breadth first in file order, then the implicit
    /// `text/plain` and `application/octet-stream` rules. Cycles are cut where they close.
    pub fn chain(&self, mime: &str) -> Vec<String> {
        let mut chain = vec![mime.to_owned()];
        let mut next = 0;

        while let Some(current) = chain.get(next) {
            for parent in self.parents.get(current).into_iter().flatten() {
                if !chain.contains(parent) {
                    chain.push(parent.clone());
                }
            }

            next += 1;
        }

        let implicit = chain
            .iter()
            .any(|kind| kind.starts_with("text/"))
            .then_some(PLAIN)
            .into_iter()
            .chain((!mime.starts_with("inode/")).then_some(OCTET_STREAM));

        for kind in implicit {
            if !chain.iter().any(|known| known == kind) {
                chain.push(kind.to_owned());
            }
        }

        chain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_parents_breadth_first_with_implicit_rules() {
        let parents = MimeParents::parse(
            "image/svg+xml application/xml\nimage/svg+xml text/plain\napplication/xml text/plain\n",
        );

        assert_eq!(
            parents.chain("image/svg+xml"),
            [
                "image/svg+xml",
                "application/xml",
                "text/plain",
                "application/octet-stream"
            ],
        );
    }

    #[test]
    fn follows_depth_beyond_one_level() {
        let parents = MimeParents::parse("a/a b/b\nb/b c/c\nc/c d/d\n");

        assert_eq!(
            parents.chain("a/a"),
            ["a/a", "b/b", "c/c", "d/d", "application/octet-stream"],
        );
    }

    #[test]
    fn cuts_cycles() {
        let parents = MimeParents::parse("a/a b/b\nb/b a/a\nc/c c/c\n");

        assert_eq!(
            parents.chain("a/a"),
            ["a/a", "b/b", "application/octet-stream"]
        );
        assert_eq!(parents.chain("c/c"), ["c/c", "application/octet-stream"]);
    }

    #[test]
    fn missing_files_and_bad_lines_leave_only_implicit_rules() {
        let missing = MimeParents::from_dirs(&[PathBuf::from("/nonexistent/stilra-mime")]);

        assert_eq!(
            missing.chain("text/x-nix"),
            ["text/x-nix", "text/plain", "application/octet-stream"]
        );
        assert_eq!(
            missing.chain("text/plain"),
            ["text/plain", "application/octet-stream"]
        );

        let bad = MimeParents::parse("\nonly-one\nthree words here\n# c\n");

        assert_eq!(bad.chain("a/a"), ["a/a", "application/octet-stream"]);
    }

    #[test]
    fn inode_types_skip_octet_stream() {
        let parents = MimeParents::parse("inode/mount-point inode/directory\n");

        assert_eq!(
            parents.chain("inode/mount-point"),
            ["inode/mount-point", "inode/directory"]
        );
    }

    #[test]
    fn duplicate_lines_across_files_keep_one_parent() {
        let mut parents = MimeParents::parse("a/a b/b\n");
        parents.add("a/a b/b\na/a c/c\n");

        assert_eq!(
            parents.chain("a/a"),
            ["a/a", "b/b", "c/c", "application/octet-stream"]
        );
    }
}
