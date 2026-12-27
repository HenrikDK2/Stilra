//! Indexed desktop-entry catalog for process identity lookup.

use super::{COMM_BYTES, Identity, appimage, command, single_line};
use std::{collections::HashMap, fs, sync::Arc};
use stilra_desktop::Applications;

// Match Applications::find precedence. A shortcut may invoke the same
// executable as the client without owning the client's process name.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Source {
    Normalized,
    Executable,
    WindowClass,
    Suffix,
    DesktopId,
}

#[derive(Default)]
pub(in crate::metrics) struct Catalog {
    // None marks collisions, including aliases sharing a Linux comm prefix.
    pub(super) names: HashMap<String, (Source, Option<Arc<Identity>>)>,
    // Exact executable paths from Exec= (e.g. pinned AppImages). None marks collisions.
    exec_paths: HashMap<String, Option<Arc<Identity>>>,
    // Exact desktop IDs for systemd scope lookup, paired with whether the entry is a terminal.
    pub(super) desktop_ids: HashMap<String, (Arc<Identity>, bool)>,
    pub icons: Arc<HashMap<String, String>>,
}

impl Catalog {
    pub fn installed() -> Self {
        Self::scan(&Applications::installed())
    }

    pub(super) fn scan(apps: &Applications) -> Self {
        let mut catalog = Self::default();

        for entry in apps.visible() {
            if let Some(icon) = &entry.icon {
                Arc::make_mut(&mut catalog.icons).insert(entry.id.clone(), icon.clone());
            }

            let identity = Arc::new(Identity::desktop(
                single_line(&entry.name),
                entry.id.clone(),
            ));
            let terminal =
                entry.terminal || entry.categories.iter().any(|c| c == "TerminalEmulator");
            catalog
                .desktop_ids
                .insert(entry.id.clone(), (Arc::clone(&identity), terminal));

            if let Some(words) = entry.command(&[]) {
                let refs: Vec<&str> = words.iter().map(String::as_str).collect();
                let extracted = command::extract_command(&refs);

                if let Some(exec_path) = extracted.exec_path {
                    catalog.insert_exec_path(exec_path, &identity);
                }

                for alias in extracted.aliases {
                    catalog.insert_with_variants(&alias, Source::Executable, &identity);
                }
            }

            for (alias, source) in [
                (entry.startup_wm_class.as_deref(), Source::WindowClass),
                (entry.id.rsplit('.').next(), Source::Suffix),
                (Some(entry.id.as_str()), Source::DesktopId),
            ] {
                let Some(alias) = alias else { continue };
                let name = alias.to_ascii_lowercase();

                if !command::specific(&name) {
                    continue;
                }

                catalog.insert_with_variants(&name, source, &identity);
            }
        }

        catalog
    }

    fn insert_with_variants(&mut self, name: &str, source: Source, identity: &Arc<Identity>) {
        self.insert(name, source, identity);
        self.insert(&format!(".{name}-wrapped"), source, identity);

        for variant in command::normalized_variants(name).into_iter().flatten() {
            if command::specific(&variant) {
                self.insert(&variant, Source::Normalized, identity);
                self.insert(&format!(".{variant}-wrapped"), Source::Normalized, identity);
            }
        }
    }

    fn insert_exec_path(&mut self, path: String, identity: &Arc<Identity>) {
        let canon = appimage::is_appimage_path(&path)
            .then(|| fs::canonicalize(&path).ok())
            .flatten()
            .and_then(|p| p.into_os_string().into_string().ok())
            .filter(|p| p != &path);

        for key in [Some(path), canon].into_iter().flatten() {
            self.exec_paths
                .entry(key)
                .and_modify(|current| {
                    if current
                        .as_ref()
                        .is_some_and(|app| !Arc::ptr_eq(app, identity))
                    {
                        *current = None;
                    }
                })
                .or_insert_with(|| Some(Arc::clone(identity)));
        }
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
                source.min(Source::Executable)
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

    pub(super) fn lookup_name(&self, name: &str) -> Option<Arc<Identity>> {
        if !command::specific(name) {
            return None;
        }

        if let Some((_, identity)) = self.names.get(name) {
            return identity.clone();
        }

        for variant in command::normalized_variants(name).into_iter().flatten() {
            if let Some((_, identity)) = self.names.get(&variant) {
                return identity.clone();
            }
        }

        None
    }

    pub(super) fn lookup_exec_path(&self, raw_path: &str) -> Option<Arc<Identity>> {
        if let Some(entry) = self.exec_paths.get(raw_path) {
            return entry.clone();
        }

        if raw_path.starts_with('/')
            && let Ok(canon) = fs::canonicalize(raw_path)
            && let Some(text) = canon.to_str()
            && let Some(entry) = self.exec_paths.get(text)
        {
            return entry.clone();
        }

        None
    }
}
