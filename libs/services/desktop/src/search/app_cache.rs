//! Persistent list of the visible applications, so a launch parses no `.desktop` file.
//!
//! The blob holds the application directories and every `.desktop` file with the state
//! it had before parsing, then the parsed entries. It is served only while every state
//! still holds; [`revalidate`] checks that on a worker and rebuilds the list when not.

use std::path::PathBuf;

use super::cache::{Reader, State, cache_file, put_bytes, put_path, put_u32, store};
use crate::{Applications, DesktopEntry, Locale};

const MAGIC: &[u8; 4] = b"SAP1";
const FILE: &str = "applications";

/// The visible, sorted application commands and the blob that reproduces them.
pub(super) struct Catalog {
    pub(super) entries: Vec<DesktopEntry>,
    blob: Vec<u8>,
}

impl Catalog {
    /// Scan `dirs` and parse every entry, stamping inputs before reading them so a change
    /// during the scan shows up as a mismatch next time.
    pub(super) fn build(dirs: &[PathBuf]) -> Self {
        let dir_states: Vec<_> = dirs
            .iter()
            .map(|dir| (dir.clone(), State::of(dir, false)))
            .collect();
        let applications = Applications::scan(dirs);
        let file_states: Vec<_> = applications
            .desktop_paths()
            .map(|path| (path.to_path_buf(), State::of(path, true)))
            .collect();
        let entries: Vec<_> = applications.visible_commands().cloned().collect();
        let blob = encode(&dir_states, &file_states, &entries);

        Self { entries, blob }
    }

    pub(super) fn save(&self) {
        save(&self.blob);
    }

    /// Write the cache on a short-lived thread; the caller keeps using the entries.
    pub(super) fn save_later(&mut self) {
        let blob = std::mem::take(&mut self.blob);
        let _ = std::thread::Builder::new()
            .name("desktop-search-save".into())
            .spawn(move || save(&blob));
    }
}

fn save(blob: &[u8]) {
    if let Some(file) = cache_file(FILE) {
        let _ = store(&file, blob);
    }
}

/// The cached list when its format, locale and application directories match.
pub(super) fn load(dirs: &[PathBuf]) -> Option<Vec<DesktopEntry>> {
    let blob = std::fs::read(cache_file(FILE)?).ok()?;
    decode(&blob, dirs).map(|parsed| parsed.entries)
}

/// Cheap check on the cache `served` came from: stat the inputs, and when any moved, build
/// and save a fresh catalog. `Some` only when it differs from what was served.
pub(super) fn revalidate(dirs: &[PathBuf], served: &[DesktopEntry]) -> Option<Vec<DesktopEntry>> {
    let current = std::fs::read(cache_file(FILE)?)
        .ok()
        .and_then(|blob| decode(&blob, dirs))
        .is_some_and(|parsed| parsed.holds());

    if current {
        return None;
    }

    let fresh = Catalog::build(dirs);
    fresh.save();
    let differs = !same(&fresh.entries, served);

    differs.then_some(fresh.entries)
}

fn same(left: &[DesktopEntry], right: &[DesktopEntry]) -> bool {
    let mut one = Vec::new();
    let mut two = Vec::new();
    left.iter().for_each(|entry| put_entry(&mut one, entry));
    right.iter().for_each(|entry| put_entry(&mut two, entry));

    one == two
}

struct Parsed {
    entries: Vec<DesktopEntry>,
    dirs: Vec<(PathBuf, State)>,
    files: Vec<(PathBuf, State)>,
}

impl Parsed {
    fn holds(&self) -> bool {
        let check =
            |(path, state): &(PathBuf, State), with_size| state.holds(&State::of(path, with_size));

        self.dirs.iter().all(|item| check(item, false))
            && self.files.iter().all(|item| check(item, true))
    }
}

fn encode(
    dirs: &[(PathBuf, State)],
    files: &[(PathBuf, State)],
    entries: &[DesktopEntry],
) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    put_bytes(&mut out, locale_key().as_bytes());

    for list in [dirs, files] {
        put_u32(&mut out, list.len());
        for (path, state) in list {
            put_path(&mut out, path);
            state.put(&mut out);
        }
    }

    put_u32(&mut out, entries.len());
    entries.iter().for_each(|entry| put_entry(&mut out, entry));

    out
}

fn decode(blob: &[u8], expected_dirs: &[PathBuf]) -> Option<Parsed> {
    let mut reader = Reader::new(blob.strip_prefix(MAGIC)?);

    if reader.text()? != locale_key() {
        return None;
    }

    let mut lists = [Vec::new(), Vec::new()];
    for list in &mut lists {
        for _ in 0..reader.count()? {
            list.push((reader.path()?, State::take(&mut reader)?));
        }
    }
    let [dirs, files] = lists;

    if !dirs.iter().map(|(path, _)| path).eq(expected_dirs) {
        return None;
    }

    let mut entries = Vec::new();
    for _ in 0..reader.count()? {
        entries.push(take_entry(&mut reader)?);
    }

    reader.done().then_some(Parsed {
        entries,
        dirs,
        files,
    })
}

fn locale_key() -> String {
    format!("{:?}", Locale::from_env())
}

fn put_optional(out: &mut Vec<u8>, value: Option<&str>) {
    out.push(u8::from(value.is_some()));
    put_bytes(out, value.unwrap_or("").as_bytes());
}

fn put_list(out: &mut Vec<u8>, values: &[String]) {
    put_u32(out, values.len());
    values
        .iter()
        .for_each(|value| put_bytes(out, value.as_bytes()));
}

/// Destructured without `..`, so a new `DesktopEntry` field cannot miss the cache.
fn put_entry(out: &mut Vec<u8>, entry: &DesktopEntry) {
    let DesktopEntry {
        id,
        path,
        name,
        icon,
        exec,
        try_exec,
        no_display,
        hidden,
        terminal,
        desktop_names,
        startup_wm_class,
        pin_source_id,
        mime_types,
        categories,
    } = entry;

    put_bytes(out, id.as_bytes());
    put_path(out, path);
    put_bytes(out, name.as_bytes());
    put_optional(out, icon.as_deref());
    put_optional(out, exec.as_deref());
    put_optional(out, try_exec.as_deref());
    out.extend([*no_display as u8, *hidden as u8, *terminal as u8]);
    put_list(out, desktop_names);
    put_optional(out, startup_wm_class.as_deref());
    put_optional(out, pin_source_id.as_deref());
    put_list(out, mime_types);
    put_list(out, categories);
}

fn take_optional(reader: &mut Reader<'_>) -> Option<Option<String>> {
    let present = reader.u8()? != 0;
    let text = reader.text()?;

    Some(present.then(|| text.to_owned()))
}

fn take_list(reader: &mut Reader<'_>) -> Option<Vec<String>> {
    (0..reader.count()?)
        .map(|_| reader.text().map(str::to_owned))
        .collect()
}

fn take_entry(reader: &mut Reader<'_>) -> Option<DesktopEntry> {
    Some(DesktopEntry {
        id: reader.text()?.to_owned(),
        path: reader.path()?,
        name: reader.text()?.to_owned(),
        icon: take_optional(reader)?,
        exec: take_optional(reader)?,
        try_exec: take_optional(reader)?,
        no_display: reader.u8()? != 0,
        hidden: reader.u8()? != 0,
        terminal: reader.u8()? != 0,
        desktop_names: take_list(reader)?,
        startup_wm_class: take_optional(reader)?,
        pin_source_id: take_optional(reader)?.map(String::into_boxed_str),
        mime_types: take_list(reader)?,
        categories: take_list(reader)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> DesktopEntry {
        DesktopEntry {
            id: id.into(),
            path: std::path::Path::new("/usr/share/applications").join(format!("{id}.desktop")),
            name: "Editor".into(),
            icon: Some("edit".into()),
            exec: Some("editor %F".into()),
            terminal: true,
            mime_types: vec!["text/plain".into()],
            pin_source_id: Some("orig".into()),
            ..DesktopEntry::default()
        }
    }

    #[test]
    fn entries_round_trip() {
        let entries = vec![entry("a"), entry("b")];
        let dirs = vec![(PathBuf::from("/x"), State::Absent)];
        let blob = encode(&dirs, &[], &entries);
        let parsed = decode(&blob, &[PathBuf::from("/x")]).unwrap();

        assert!(same(&parsed.entries, &entries));
        assert_eq!(parsed.entries[1].pin_source_id.as_deref(), Some("orig"));
        assert!(decode(&blob, &[PathBuf::from("/y")]).is_none());
        assert!(decode(&blob[..blob.len() - 1], &[PathBuf::from("/x")]).is_none());
    }

    #[test]
    fn cached_catalog_holds_until_an_input_changes() {
        use std::{
            fs,
            time::{Duration, SystemTime},
        };

        let sandbox = stilra_test::Sandbox::new("app-cache");
        let dir = sandbox.create_dir("applications");
        let file = dir.join("editor.desktop");
        let text = "[Desktop Entry]\nType=Application\nName=Editor\nExec=editor\n";
        fs::write(&file, text).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        for path in [&file, &dir] {
            fs::File::open(path).unwrap().set_modified(old).unwrap();
        }

        let dirs = vec![dir.clone()];
        let catalog = Catalog::build(&dirs);
        let parsed = decode(&catalog.blob, &dirs).unwrap();
        assert!(parsed.holds());
        assert!(same(&parsed.entries, &Catalog::build(&dirs).entries));
        assert_eq!(parsed.entries[0].name, "Editor");

        fs::write(&file, text.replace("Editor", "Writer")).unwrap();
        assert!(!parsed.holds());
        assert_eq!(Catalog::build(&dirs).entries[0].name, "Writer");
    }
}
