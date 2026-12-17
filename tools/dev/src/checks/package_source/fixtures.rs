//! Isolated file mutations for the Nix component source identity check.

use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

pub const DATA: &str = "packages/stilra-panel/main/data/source-fixture.txt";
pub const MAIN: &str = "packages/stilra-files/main/src/main.rs";
pub const FILES_MANIFEST: &str = "packages/stilra-files/main/Cargo.toml";

pub enum Opt {
    Bool(bool),
    Str(&'static str),
}

/// One Nix evaluation case: a source tree and the options passed to the inspector.
pub struct Case {
    pub name: String,
    pub dir: PathBuf,
    pub options: Vec<(&'static str, Opt)>,
}

pub enum Kind {
    Dir,
    File(PathBuf),
    Link(PathBuf),
}

pub struct Entry {
    pub relative: PathBuf,
    pub kind: Kind,
}

/// Write a new file beside `path` and rename it over, which breaks fixture hardlinks.
pub fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".source-check-tmp");
    let temporary = path.with_file_name(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    io::Write::write_all(&mut file, contents)?;
    fs::rename(&temporary, path)
}

pub fn append(root: &Path, relative: &str, text: &str) -> io::Result<()> {
    let path = root.join(relative);
    let mut contents = fs::read(&path)?;
    contents.extend_from_slice(text.as_bytes());
    replace(&path, &contents)
}

/// The snapshot is immutable. Parents come before children; scan errors propagate.
pub fn source_entries(base: &Path) -> io::Result<Vec<Entry>> {
    let mut found = Vec::new();
    walk(base, Path::new(""), &mut found)?;

    Ok(found)
}

fn walk(directory: &Path, parent: &Path, found: &mut Vec<Entry>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let relative = parent.join(entry.file_name());
        let kind = entry.file_type()?;

        if kind.is_symlink() {
            found.push(Entry {
                relative,
                kind: Kind::Link(fs::read_link(entry.path())?),
            });
        } else if kind.is_dir() {
            found.push(Entry {
                relative: relative.clone(),
                kind: Kind::Dir,
            });
            walk(&entry.path(), &relative, found)?;
        } else {
            found.push(Entry {
                relative,
                kind: Kind::File(entry.path()),
            });
        }
    }

    Ok(())
}

fn chmod(path: &Path, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

/// Hardlink a tree; `writable` copies files instead, so patches never reach a shared inode.
pub fn clone_tree(entries: &[Entry], target: &Path, writable: bool) -> io::Result<()> {
    fs::create_dir(target)?;

    if writable {
        chmod(target, 0o755)?;
    }

    for entry in entries {
        let path = target.join(&entry.relative);

        match &entry.kind {
            Kind::Link(link) => symlink(link, &path)?,
            Kind::Dir => {
                fs::create_dir(&path)?;

                if writable {
                    chmod(&path, 0o755)?;
                }
            }
            Kind::File(source) if writable => {
                fs::copy(source, &path)?;
                chmod(&path, fs::metadata(source)?.permissions().mode() | 0o600)?;
            }
            Kind::File(source) => fs::hard_link(source, &path)?,
        }
    }

    Ok(())
}

pub fn unlisted_dependency(target: &Path) -> io::Result<()> {
    let krate = target.join("nix/unlisted-crate");
    fs::create_dir(&krate)?;
    fs::create_dir(krate.join("src"))?;
    fs::write(
        krate.join("Cargo.toml"),
        "[package]\nname = 'source-fixture'\nversion = '0.1.0'\n",
    )?;
    fs::write(krate.join("src/lib.rs"), "pub fn fixture() {}\n")?;
    let dependency =
        "\n[build-dependencies]\nsource-fixture = { path = '../../../nix/unlisted-crate' }\n";

    append(target, FILES_MANIFEST, dependency)
}
