//! Display metadata only. Controls and process protections keep using the kernel identity.
use super::Process;
use std::{borrow::Cow, collections::HashMap, fs, io::Read, path::Path, sync::Arc};
use stilra_desktop::Applications;

const COMM_BYTES: usize = 15;

#[derive(Debug)]
pub(crate) struct Identity {
    name: String,
    desktop_id: Option<String>,
}

impl Identity {
    pub(super) fn is_launcher(&self) -> bool {
        self.desktop_id.is_some()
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
}

// Match Applications::find precedence. A shortcut may invoke the same
// executable as the client without owning the client's process name.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Executable,
    WindowClass,
    Suffix,
    DesktopId,
}

#[derive(Default)]
pub(super) struct Catalog {
    // None marks collisions, including aliases sharing a Linux comm prefix.
    names: HashMap<String, (Source, Option<Arc<Identity>>)>,
    pub icons: Arc<HashMap<String, String>>,
}

impl Catalog {
    pub fn installed() -> Self {
        Self::scan(&Applications::installed())
    }

    fn scan(apps: &Applications) -> Self {
        let mut catalog = Self::default();
        for entry in apps.visible() {
            if let Some(icon) = &entry.icon {
                Arc::make_mut(&mut catalog.icons).insert(entry.id.clone(), icon.clone());
            }
            let identity = Arc::new(Identity {
                name: single_line(&entry.name),
                desktop_id: Some(entry.id.clone()),
            });
            let executable = entry.command_basename();
            for (alias, source) in [
                (executable.as_deref(), Source::Executable),
                (entry.startup_wm_class.as_deref(), Source::WindowClass),
                (entry.id.rsplit('.').next(), Source::Suffix),
                (Some(entry.id.as_str()), Source::DesktopId),
            ] {
                let Some(alias) = alias else { continue };
                let name = alias.to_ascii_lowercase();
                if !specific(&name) {
                    continue;
                }
                catalog.insert(&name, source, &identity);
                catalog.insert(&format!(".{name}-wrapped"), source, &identity);
            }
        }
        catalog
    }

    fn insert(&mut self, alias: &str, source: Source, identity: &Arc<Identity>) {
        for name in [
            Some(alias),
            alias.get(..COMM_BYTES).filter(|_| alias.len() > COMM_BYTES),
        ]
        .into_iter()
        .flatten()
        {
            // A 15-byte comm may be a prefix of a different executable.
            // Keep those collisions unresolved until exe confirms the name.
            let rank = if name.len() == COMM_BYTES {
                Source::Executable
            } else {
                source
            };
            let (best, current) = self
                .names
                .entry(name.to_owned())
                .or_insert_with(|| (rank, Some(Arc::clone(identity))));
            if rank > *best {
                *best = rank;
                *current = Some(Arc::clone(identity));
            } else if rank == *best
                && current
                    .as_ref()
                    .is_some_and(|app| !Arc::ptr_eq(app, identity))
            {
                *current = None;
            }
        }
    }

    pub fn resolve(&self, path: &Path, comm: &str) -> Option<Arc<Identity>> {
        if comm == "stilra-polkit" {
            return role(path).map(background);
        }
        // Only consult the pinned exe link for a potentially truncated wrapper
        // or launcher. Never infer a name from a disagreeing executable path.
        let mut buffer = [0; COMM_BYTES];
        let short = lowercase(comm, &mut buffer);
        let executable = (comm.len() == COMM_BYTES
            && (comm.starts_with('.') || self.names.contains_key(&*short)))
        .then(|| fs::read_link(path.join("exe")).ok())
        .flatten();
        let full = executable
            .as_deref()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .filter(|name| name.starts_with(comm));
        let key = full.map_or(short, |name| Cow::Owned(name.to_ascii_lowercase()));
        if let Some((_, identity)) = self.names.get(&*key) {
            return identity.clone();
        }
        let name = full.unwrap_or(comm);
        let unwrapped = name.strip_prefix('.')?.strip_suffix("-wrapped")?;
        (!unwrapped.is_empty()).then(|| background(unwrapped))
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
    let name = binary
        .strip_prefix('.')
        .and_then(|s| s.strip_suffix("-wrapped"))
        .unwrap_or(binary);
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
    })
}

// A launcher using a common interpreter or dispatcher does not own it.
fn specific(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with("python")
        && !matches!(
            name,
            "env"
                | "sh"
                | "bash"
                | "dash"
                | "zsh"
                | "fish"
                | "java"
                | "node"
                | "electron"
                | "flatpak"
                | "snap"
                | "wine"
                | "gio"
                | "xdg-open"
        )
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
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => ' ',
            ch if ch.is_control() => ' ',
            ch => ch,
        })
        .collect()
}

#[cfg(test)]
mod tests;
