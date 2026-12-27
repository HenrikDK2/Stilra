//! Bounded procfs reads and wrapped/interpreted process matching.

use super::{Catalog, Identity, command};
use std::{fs::File, io::Read, path::Path, sync::Arc};

pub(super) const CMDLINE_LIMIT: usize = 4096;
pub(super) const CGROUP_LIMIT: usize = 4096;
pub(super) const ENVIRON_LIMIT: usize = 65_536;

/// Reads at most `limit` bytes, returning whether the file exceeded the cap.
pub(super) fn read_bounded(path: &Path, limit: usize) -> Option<(Vec<u8>, bool)> {
    let mut buffer = Vec::new();
    File::open(path)
        .ok()?
        .take((limit + 1) as u64)
        .read_to_end(&mut buffer)
        .ok()?;
    let truncated = buffer.len() > limit;

    if truncated {
        buffer.truncate(limit);
    }

    Some((buffer, truncated))
}

/// Bounded `/proc/<pid>/cmdline` bytes with any truncated final token removed.
pub(super) struct Cmdline {
    bytes: Vec<u8>,
}

impl Cmdline {
    pub(super) fn read(proc_path: &Path) -> Option<Self> {
        let (mut bytes, truncated) = read_bounded(&proc_path.join("cmdline"), CMDLINE_LIMIT)?;

        if truncated {
            let end = bytes.iter().rposition(|&b| b == 0)?;
            bytes.truncate(end);
        } else if bytes.last() == Some(&0) {
            bytes.pop();
        }

        (!bytes.is_empty()).then_some(Self { bytes })
    }

    pub(super) fn words(&self) -> Vec<&str> {
        self.bytes
            .split(|&b| b == 0)
            .map_while(|word| std::str::from_utf8(word).ok())
            .filter(|word| !word.is_empty())
            .collect()
    }
}

/// Matches wrapped or interpreted processes using `exe` and `cmdline` against
/// trusted desktop entries without exposing arguments in the UI.
pub(super) fn match_exe_or_cmdline(
    catalog: &Catalog,
    comm: &str,
    exe: Option<&Path>,
    cmdline: &[&str],
) -> Option<Arc<Identity>> {
    let exe_unwrapped = exe
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .map(|name| command::unwrap_nix_wrapper(name).to_ascii_lowercase());

    if let Some(path) = exe.and_then(Path::to_str)
        && let Some(identity) = catalog.lookup_exec_path(path)
    {
        return Some(identity);
    }

    if let Some(ref name) = exe_unwrapped
        && let Some(identity) = lookup_with_stem(catalog, name)
    {
        return Some(identity);
    }

    if cmdline.is_empty() {
        return None;
    }

    let extracted = command::extract_command(cmdline);

    if let Some(ref path) = extracted.exec_path
        && let Some(identity) = catalog.lookup_exec_path(path)
    {
        return Some(identity);
    }

    for alias in &extracted.aliases {
        if let Some(identity) = catalog.lookup_name(alias) {
            return Some(identity);
        }
    }

    let comm_unwrapped = command::unwrap_nix_wrapper(comm).to_ascii_lowercase();
    let wrapped_runtime = !command::specific(&comm_unwrapped)
        || exe_unwrapped
            .as_deref()
            .is_some_and(|name| !command::specific(name));

    if !extracted.dispatched && wrapped_runtime && cmdline.len() > 1 {
        let mut fallback = Vec::new();
        command::extract_first_target(&cmdline[1..], &mut fallback);

        for alias in &fallback {
            if let Some(identity) = catalog.lookup_name(alias) {
                return Some(identity);
            }
        }
    }

    None
}

fn lookup_with_stem(catalog: &Catalog, name: &str) -> Option<Arc<Identity>> {
    if let Some(identity) = catalog.lookup_name(name) {
        return Some(identity);
    }

    let stem = command::strip_script_ext(name)?;
    catalog.lookup_name(stem)
}
