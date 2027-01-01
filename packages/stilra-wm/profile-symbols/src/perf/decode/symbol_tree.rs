//! The private tree of symbol links that `perf script` reads names from.

use super::{build_ids, parse};
use crate::diagnostics::{self, Stage as DiagnosticStage};
use crate::perf::{checked_debug, debug_roots, elf_id, splitlines};
use crate::progress::{Scope, Stage};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// Link build-id-verified mapped ELFs into `tree`.
pub(super) fn symbol_tree(
    executable: &Path,
    data: &Path,
    tree: &Path,
    progress: &Scope<'_>,
) -> (Vec<String>, HashSet<String>, HashMap<String, PathBuf>) {
    let _tree = diagnostics::stage(DiagnosticStage::SymbolTree);
    let result = progress.run(Stage::BuildIds, || {
        diagnostics::during(DiagnosticStage::BuildIdList, || {
            build_ids::list(executable, data, tree)
        })
    });
    let roots = debug_roots(&[]);
    let mut problems = Vec::new();
    let mut aliases = HashSet::new();
    let mut debug_files = HashMap::new();

    let validation = diagnostics::stage(DiagnosticStage::MappedElfValidation);
    for (index, line) in splitlines(&result.stdout).into_iter().enumerate() {
        let Some((build_id, filename)) = parse::build_id(line) else {
            continue;
        };

        let original = Path::new(filename);
        let dotted = original
            .components()
            .any(|part| part == Component::ParentDir);

        let progress = progress.item(index);
        if progress.run(Stage::MappedElf, || {
            dotted || !original.is_file() || elf_id(original).as_deref() != Some(build_id)
        }) {
            problems.push(format!(
                "missing or mismatched mapped ELF: {filename} ({build_id})"
            ));
            continue;
        }

        let (debug, rejected) = progress.run(Stage::SplitDebug, || checked_debug(build_id, &roots));
        problems.extend(
            rejected
                .iter()
                .map(|candidate| format!("mismatched split symbols: {candidate}")),
        );
        let mapped = tree.join(original.strip_prefix("/").unwrap_or(original));

        if aliases.contains(filename) {
            continue;
        }

        if let Err(error) = mapped
            .parent()
            .ok_or_else(|| std::io::Error::other("missing symbol directory"))
            .and_then(std::fs::create_dir_all)
            .and_then(|()| std::os::unix::fs::symlink(original, &mapped))
        {
            problems.push(format!(
                "cannot link verified symbols for {filename}: {error}"
            ));
            continue;
        }

        aliases.insert(filename.to_owned());

        if let Some(debug) = debug {
            debug_files.insert(filename.to_owned(), debug);
        }
    }

    drop(validation);
    if result.returncode != 0 || !result.stderr.trim().is_empty() {
        let stderr = result.stderr.trim();
        problems.push(if stderr.is_empty() {
            "perf buildid-list failed".into()
        } else {
            stderr.to_owned()
        });
    }

    (problems, aliases, debug_files)
}

/// A private temporary directory, removed on drop.
pub(super) struct TemporaryDirectory(pub(super) PathBuf);

impl TemporaryDirectory {
    pub(super) fn new(prefix: &str) -> std::io::Result<Self> {
        crate::host::mkdtemp(prefix, &std::env::temp_dir()).map(Self)
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        crate::host::remove_tree(&self.0);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::TemporaryDirectory;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn temporary_directory_is_private_and_rejects_traversal() {
        assert!(TemporaryDirectory::new("../escape").is_err());
        assert!(TemporaryDirectory::new("a/b").is_err());

        let dir = TemporaryDirectory::new("stilra-decode-test-").unwrap();
        let mode = std::fs::symlink_metadata(&dir.0)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }
}
