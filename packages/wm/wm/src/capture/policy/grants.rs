//! Versioned direct-capture grants. Legacy path-only records cannot authorize.
use super::{Image, Origin, Policy, Remember};
use std::{
    fs,
    io::{self, Write},
    path::PathBuf,
};

impl Policy {
    pub(crate) fn save(&mut self, origin: &Origin) {
        if self.remember == Remember::Never || origin.sandbox.is_some() || !recordable(&origin.exe)
        {
            return;
        }
        let Some(image) = origin.image() else { return };
        if self.saved.contains(image) {
            return;
        }
        self.saved.retain(|saved| saved.path != image.path);
        self.saved.push(image.clone());

        if let Some(path) = &self.file
            && let Err(error) = append_line(path, image)
        {
            stilra_log::warn!("app", "share-direct save failed: {error}");
        }
    }
}

/// `$XDG_STATE_HOME/stilra/share-direct`, else `$HOME/.local/state/stilra/share-direct`.
pub(super) fn saved_file() -> Option<PathBuf> {
    let state = match std::env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        Some(state) => PathBuf::from(state),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".local/state"),
    };

    Some(state.join("stilra/share-direct"))
}

pub(super) fn recordable(exe: &str) -> bool {
    exe.starts_with('/') && !exe.contains(['\n', '\r', '\0'])
}

pub(super) fn saved_records(text: &str) -> impl Iterator<Item = Image> {
    text.split_inclusive('\n')
        .filter_map(|line| line.strip_suffix('\n'))
        .filter_map(Image::parse)
}

fn append_line(path: &std::path::Path, image: &Image) -> io::Result<()> {
    let directory = path.parent().expect("state file has a parent");
    fs::create_dir_all(directory)?;
    let guard = fs::File::open(directory)?;
    guard.try_lock()?;

    let saved = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };

    stilra_os::AtomicWrite::private(path).write_with(|file| {
        for record in saved_records(&saved).filter(|record| record.path != image.path) {
            writeln!(file, "{}", record.record())?;
        }

        writeln!(file, "{}", image.record())
    })
}
