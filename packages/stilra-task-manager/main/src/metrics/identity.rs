//! Display metadata only. Controls and process protections keep using the kernel identity.
mod appimage;
mod catalog;
mod command;
mod launchers;
mod probe;
mod scope;

use super::Process;
pub(super) use catalog::Catalog;
use std::{borrow::Cow, fs, io::Read, path::Path, sync::Arc};
#[cfg(test)]
use stilra_desktop::Applications;

const COMM_BYTES: usize = 15;

#[derive(Debug)]
pub(crate) struct Identity {
    name: String,
    desktop_id: Option<String>,
    group_key: Option<String>,
}

impl Identity {
    pub(super) fn desktop(name: String, desktop_id: String) -> Self {
        Self {
            name,
            desktop_id: Some(desktop_id),
            group_key: None,
        }
    }

    pub(super) fn appimage(name: String, group_key: String) -> Self {
        Self {
            name,
            desktop_id: None,
            group_key: Some(group_key),
        }
    }

    pub(super) fn is_application(&self) -> bool {
        self.desktop_id.is_some() || self.group_key.is_some()
    }
}

impl Process {
    pub fn display_name(&self) -> &str {
        self.identity.as_ref().map_or(&self.name, |i| &i.name)
    }

    pub fn matches_name(&self, needle: &str) -> bool {
        // perf-ok: Unicode to_lowercase (final-sigma rule) has no allocation-free equivalent.
        self.name.to_lowercase().contains(needle)
            || (self.identity.is_some() && self.display_name().to_lowercase().contains(needle))
            || ("stilra".contains(needle)
                && (self.packaged_component
                    || self
                        .desktop_id()
                        .is_some_and(|id| id.starts_with("stilra-"))))
    }

    pub fn desktop_id(&self) -> Option<&str> {
        self.identity.as_ref()?.desktop_id.as_deref()
    }

    pub fn group_key(&self) -> Option<&str> {
        let identity = self.identity.as_ref()?;
        identity
            .desktop_id
            .as_deref()
            .or(identity.group_key.as_deref())
    }
}

impl Catalog {
    pub fn resolve(&self, path: &Path, comm: &str) -> Option<Arc<Identity>> {
        if comm == "stilra-polkit" {
            return role(path).map(background);
        }

        // Only consult the pinned exe link for a potentially truncated wrapper
        // or launcher on the fast path.
        let mut buffer = [0; COMM_BYTES];
        let short = lowercase(comm, &mut buffer);
        let fast_exe = (comm.len() == COMM_BYTES
            && (comm.starts_with('.') || self.names.contains_key(&*short)))
        .then(|| fs::read_link(path.join("exe")).ok());
        let exe_path = fast_exe.as_ref().and_then(Option::as_deref);
        let full = exe_path
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .filter(|name| name.starts_with(comm));
        let key = full.map_or(short, |name| Cow::Owned(name.to_ascii_lowercase()));

        let fast_hit = self.names.get(&*key);
        if let Some((_, Some(identity))) = fast_hit {
            return Some(Arc::clone(identity));
        }

        let slow_exe = fast_exe
            .is_none()
            .then(|| fs::read_link(path.join("exe")).ok());
        let exe = exe_path.or_else(|| slow_exe.as_ref().and_then(Option::as_deref));

        if matches!(fast_hit, Some((_, None)))
            && exe
                .and_then(Path::file_name)
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.eq_ignore_ascii_case(&key)
                        || command::unwrap_nix_wrapper(name).eq_ignore_ascii_case(&key)
                })
        {
            return None;
        }

        let mut scratch = Vec::new();
        let cmdline_appimage =
            match probe::match_exe_or_cmdline(self, path, comm, exe, &mut scratch) {
                probe::ProbeMatch::Identity(identity) => return Some(identity),
                probe::ProbeMatch::None { cmdline_appimage } => cmdline_appimage,
            };

        if let Some(app_path) = appimage::detect_path(path, exe, cmdline_appimage, &mut scratch)
            && let Some(identity) = appimage::resolve(self, &app_path)
        {
            return Some(identity);
        }

        if let Some(id) = scope::read_scope_id(path, &mut scratch)
            && let Some((identity, terminal)) = self.desktop_ids.get(&id)
            && !terminal
        {
            return Some(Arc::clone(identity));
        }

        let name = full.unwrap_or(comm);
        let unwrapped = command::unwrap_nix_wrapper(name);
        (unwrapped != name).then(|| background(unwrapped))
    }
}

/// ASCII-lowercases a kernel comm on the stack; longer names fall back to a String.
fn lowercase<'a>(name: &'a str, buffer: &'a mut [u8; COMM_BYTES]) -> Cow<'a, str> {
    let Some(bytes) = buffer.get_mut(..name.len()) else {
        return Cow::Owned(name.to_ascii_lowercase());
    };

    bytes.copy_from_slice(name.as_bytes());
    bytes.make_ascii_lowercase();
    // ASCII lowercasing keeps UTF-8 valid.
    std::str::from_utf8(bytes).map_or_else(|_| Cow::Owned(name.to_ascii_lowercase()), Cow::Borrowed)
}

/// Search alias only. The desktop's short executable names are generic, so
/// require the matching component, version and bin path from nix/packages.nix.
/// Failure to read exe (e.g. another UID) never suppresses a process row.
pub(super) fn packaged_component(path: &Path, comm: &str) -> bool {
    if !comm.starts_with("stilra-") && !comm.starts_with(".stilra-") {
        return false;
    }

    let Ok(exe) = fs::read_link(path.join("exe")) else {
        return false;
    };

    // comm is cut to 15 bytes, so take the full binary name from exe.
    let Some(binary) = exe
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| name.starts_with(comm))
    else {
        return false;
    };

    let name = command::unwrap_nix_wrapper(binary);
    if !matches!(
        name,
        "stilra-wm"
            | "stilra-panel"
            | "stilra-wallpaper"
            | "stilra-portal"
            | "stilra-osd"
            | "stilra-lock"
            | "stilra-files"
            | "stilra-screenshot"
            | "stilra-image-viewer"
    ) {
        return false;
    }
    let Some((hash, package)) = exe
        .to_str()
        .and_then(|s| s.strip_prefix("/nix/store/"))
        .and_then(|s| s.split_once('-'))
    else {
        return false;
    };
    hash.len() == 32
        && hash
            .bytes()
            .all(|b| b"0123456789abcdfghijklmnpqrsvwxyz".contains(&b))
        && package == format!("{name}-{}/bin/{binary}", env!("CARGO_PKG_VERSION"))
}

fn background(name: &str) -> Arc<Identity> {
    Arc::new(Identity {
        name: single_line(name),
        desktop_id: None,
        group_key: None,
    })
}

// Only known standalone role tokens are safe to show. Discard incomplete
// arguments at the read limit and keep the agent's keyring-first precedence.
fn role(path: &Path) -> Option<&'static str> {
    let mut args = Vec::new();
    fs::File::open(path.join("cmdline"))
        .ok()?
        .take(4096)
        .read_to_end(&mut args)
        .ok()?;
    let end = args.iter().rposition(|&b| b == 0)?;
    let mut words = args[..end].split(|&b| b == 0);
    if words.next()?.rsplit(|&b| b == b'/').next()? != b"stilra-polkit" {
        return None;
    }
    let mut label = None;
    for word in words {
        match word {
            b"--network" => label = Some("stilra-polkit --network"),
            b"--keyring" => return Some("stilra-polkit --keyring"),
            _ => {}
        }
    }
    label
}

pub(super) fn single_line(name: &str) -> String {
    name.chars()
        .map(|ch| match ch {
            // Neither launcher nor process names may reorder adjacent details.
            '\u{2028}' | '\u{2029}' => ' ',
            ch if stilra_announce::reorders(ch) => ' ',
            ch => ch,
        })
        .collect()
}

#[cfg(test)]
mod appimage_tests;
#[cfg(test)]
mod probe_tests;
#[cfg(test)]
mod tests;
