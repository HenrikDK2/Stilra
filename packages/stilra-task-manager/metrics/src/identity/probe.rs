//! Bounded procfs reads and wrapped/interpreted process matching.

use super::{Catalog, Identity, command};
use std::{borrow::Cow, fs::File, io::Read, path::Path, sync::Arc};

pub(super) const CMDLINE_LIMIT: usize = 4096;
pub(super) const CGROUP_LIMIT: usize = 4096;
pub(super) const ENVIRON_LIMIT: usize = 65_536;

pub(super) enum ProbeMatch {
    Identity(Arc<Identity>),
    None { cmdline_appimage: Option<String> },
}

/// Reads at most `limit` bytes into `buf`, returning whether the file exceeded the cap.
pub(super) fn read_bounded_into(path: &Path, limit: usize, buf: &mut Vec<u8>) -> Option<bool> {
    buf.clear();
    File::open(path)
        .ok()?
        .take((limit + 1) as u64)
        .read_to_end(buf)
        .ok()?;
    let truncated = buf.len() > limit;

    if truncated {
        buf.truncate(limit);
    }

    Some(truncated)
}

fn read_cmdline_into(proc_path: &Path, buf: &mut Vec<u8>) -> bool {
    let Some(truncated) = read_bounded_into(&proc_path.join("cmdline"), CMDLINE_LIMIT, buf) else {
        return false;
    };

    if truncated {
        let Some(end) = buf.iter().rposition(|&b| b == 0) else {
            buf.clear();
            return false;
        };

        buf.truncate(end);
    } else if buf.last() == Some(&0) {
        buf.pop();
    }

    !buf.is_empty()
}

/// Matches wrapped or interpreted processes using `exe` and `cmdline` against
/// trusted desktop entries without exposing arguments in the UI.
pub(super) fn match_exe_or_cmdline(
    catalog: &Catalog,
    proc_path: &Path,
    comm: &str,
    exe: Option<&Path>,
    scratch: &mut Vec<u8>,
) -> ProbeMatch {
    let exe_unwrapped = exe
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .map(|name| command::unwrap_nix_wrapper(name).to_ascii_lowercase());

    if let Some(path) = exe.and_then(Path::to_str)
        && let Some(identity) = catalog.lookup_exec_path(path)
    {
        return ProbeMatch::Identity(identity);
    }

    if let Some(ref name) = exe_unwrapped
        && let Some(identity) = lookup_with_stem(catalog, name)
    {
        return ProbeMatch::Identity(identity);
    }

    if !read_cmdline_into(proc_path, scratch) {
        return ProbeMatch::None {
            cmdline_appimage: None,
        };
    }

    let words: Vec<&str> = scratch
        .split(|&b| b == 0)
        .map_while(|word| std::str::from_utf8(word).ok())
        .filter(|word| !word.is_empty())
        .collect();

    if words.is_empty() {
        return ProbeMatch::None {
            cmdline_appimage: None,
        };
    }

    let extracted = command::extract_command(&words);

    if let Some(identity) = match_extracted(catalog, &extracted) {
        return ProbeMatch::Identity(identity);
    }

    let mut cmdline_appimage = extracted.appimage_path;
    let runtime = exe_unwrapped
        .as_deref()
        .map(Cow::Borrowed)
        .unwrap_or_else(|| Cow::Owned(command::unwrap_nix_wrapper(comm).to_ascii_lowercase()));

    if !extracted.dispatched && command::is_dispatched_runtime(&runtime) {
        let unwrapped = command::unwrap_env(&words);

        if let Some((_, rest)) = unwrapped.split_first() {
            let fallback = command::extract_runtime(&runtime, rest);

            if let Some(identity) = match_extracted(catalog, &fallback) {
                return ProbeMatch::Identity(identity);
            }

            cmdline_appimage = cmdline_appimage.or(fallback.appimage_path);
        }
    }

    ProbeMatch::None { cmdline_appimage }
}

fn match_extracted(catalog: &Catalog, extracted: &command::Extracted) -> Option<Arc<Identity>> {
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

    None
}

fn lookup_with_stem(catalog: &Catalog, name: &str) -> Option<Arc<Identity>> {
    if let Some(identity) = catalog.lookup_name(name) {
        return Some(identity);
    }

    let stem = command::strip_script_ext(name)?;
    catalog.lookup_name(stem)
}
