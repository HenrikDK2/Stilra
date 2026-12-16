//! What the cached rasters depend on: the identity of every search directory and theme root.
//!
//! Installing or removing a theme changes its icon directory; NixOS profiles swap a link,
//! which changes the directory and the linked root.

use std::{
    collections::HashSet,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

/// Files in a theme root whose change means the theme changed. Package updates rebuild
/// `icon-theme.cache`; editing `index.theme` can change sizes or inheritance.
const ROOT_FILES: [&str; 2] = ["index.theme", "icon-theme.cache"];

/// How many distinct search directories a stamp checks.
pub fn dirs(icon_dirs: &[PathBuf], pixmaps: &[PathBuf]) -> usize {
    let known: HashSet<&PathBuf> = icon_dirs.iter().collect();

    icon_dirs.len() + pixmaps.iter().filter(|dir| !known.contains(dir)).count()
}

/// Name of the stamp directory for a theme chain with these `roots`.
pub fn stamp(roots: &[PathBuf], icon_dirs: &[PathBuf], pixmaps: &[PathBuf]) -> String {
    let mut hash = Fnv::new("stamp");
    let known: HashSet<&PathBuf> = icon_dirs.iter().collect();
    let extra = pixmaps.iter().filter(|dir| !known.contains(dir));

    for dir in icon_dirs.iter().chain(extra) {
        hash.path(dir);
        hash.status(dir);
    }

    for root in roots {
        hash.path(root);

        if hash.status(root) {
            ROOT_FILES
                .iter()
                .for_each(|file| _ = hash.status(&root.join(file)));
        }
    }

    hash.hex()
}

/// FNV-1a, 64 bit: stable across runs and builds, unlike the standard hasher.
pub struct Fnv(u64);

impl Fnv {
    pub fn new(domain: &str) -> Self {
        let mut hash = Self(0xcbf2_9ce4_8422_2325);
        hash.text(domain);
        hash
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }

    /// Length-prefixed, so adjacent fields never run together.
    pub fn text(&mut self, text: &str) {
        self.field(text.as_bytes());
    }

    pub fn path(&mut self, path: &Path) {
        self.field(path.as_os_str().as_bytes());
    }

    fn field(&mut self, bytes: &[u8]) {
        self.bytes(&(bytes.len() as u64).to_le_bytes());
        self.bytes(bytes);
    }

    /// Mixes in what `stat` says about `path`, following links; whether it exists.
    fn status(&mut self, path: &Path) -> bool {
        let Ok(info) = path.metadata() else {
            self.bytes(&[0]);
            return false;
        };

        for value in [
            info.dev(),
            info.ino(),
            info.size(),
            info.mtime() as u64,
            info.mtime_nsec() as u64,
            info.ctime() as u64,
            info.ctime_nsec() as u64,
        ] {
            self.bytes(&value.to_le_bytes());
        }

        true
    }

    pub fn value(&self) -> u64 {
        self.0
    }

    pub fn hex(&self) -> String {
        format!("{:016x}", self.0)
    }
}
