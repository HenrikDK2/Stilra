use crate::{DesktopEntry, Locale, application_dirs, read_app_image_icon};
use std::{
    fmt::Write as _,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use stilra_os_api::{AtomicWrite, xdg};

/// A local app validated for pinning. Prepare and install it on a worker.
/// ```no_run
/// let pin = stilra_desktop_entries::DroppedApp::prepare("Editor.AppImage".as_ref())?;
/// pin.install()?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct DroppedApp {
    pub id: String,
    pub icon: Option<String>,
    pub artwork: Option<Vec<u8>>,
    publication: Option<Publication>,
}

struct Publication {
    entry: PathBuf,
    text: String,
    artwork: Option<PathBuf>,
}

impl DroppedApp {
    /// Generates a launcher for an AppImage using its original file and window ID.
    ///
    /// ```no_run
    /// let pin = stilra_desktop_entries::DroppedApp::prepare_app_image(
    ///     "/home/me/Portable Apps/Editor.AppImage".as_ref(), "com.example.Editor",
    /// )?;
    /// pin.install()?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn prepare_app_image(path: &Path, app_id: &str) -> io::Result<Self> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected an original AppImage file",
            )
        };

        if !path.is_absolute() || !crate::is_app_image_file(path) || app_id.trim().is_empty() {
            return Err(invalid());
        }

        let path = path.canonicalize()?;

        if path
            .components()
            .any(|part| part.as_os_str().as_encoded_bytes().starts_with(b".mount_"))
        {
            return Err(invalid());
        }

        Self::prepare_canonical(path, Some(app_id))
    }

    /// Validates a launcher or executable without running or installing it.
    pub fn prepare(path: &Path) -> io::Result<Self> {
        Self::prepare_canonical(path.canonicalize()?, None)
    }

    fn prepare_canonical(path: PathBuf, app_id: Option<&str>) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "expected a local app");
        let file = stilra_sys::fs::open_regular(&path).map_err(|_| invalid())?;
        let metadata = file.metadata()?;

        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(invalid)?;
        let mut hash = DefaultHasher::new();
        path.hash(&mut hash);
        let id = format!("stilra-pin-{:016x}", hash.finish());
        let home = xdg::data_home().ok_or_else(invalid)?;
        let entry = home.join("applications").join(format!("{id}.desktop"));

        if path.extension().is_some_and(|ext| ext == "desktop") {
            let mut text = String::new();
            file.take(1024 * 1024 + 1).read_to_string(&mut text)?;

            if text.len() > 1024 * 1024 {
                return Err(invalid());
            }

            let desktop = DesktopEntry::parse(name, &text, &Locale::default())
                .filter(|entry| !entry.hidden && entry.command(&[]).is_some())
                .ok_or_else(invalid)?;
            let valid_name = name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte));
            let installed = valid_name
                && application_dirs().iter().any(|dir| {
                    dir.join(format!("{name}.desktop"))
                        .canonicalize()
                        .ok()
                        .as_ref()
                        == Some(&path)
                });

            if !installed && valid_name {
                remember_source_id(&mut text, &desktop);
            }

            let publication = (!installed).then_some(Publication {
                entry,
                text,
                artwork: None,
            });

            return Ok(Self {
                icon: desktop.icon.or_else(|| Some(name.to_string())),
                id: if installed { name.to_owned() } else { id },
                artwork: None,
                publication,
            });
        }

        if metadata.permissions().mode() & 0o111 == 0 {
            return Err(invalid());
        }

        let remembered_class = (app_id.is_none() && crate::is_app_image_file(&path))
            .then(|| DesktopEntry::load(&entry, &Locale::default()))
            .flatten()
            .and_then(|desktop| desktop.startup_wm_class);
        let path = path.to_str().ok_or_else(invalid)?;
        let artwork = read_app_image_icon(&file, 2 * 1024 * 1024);
        let artwork_path = artwork.as_ref().map(|bytes| {
            let extension = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                "png"
            } else if bytes.starts_with(b"\x1f\x8b") {
                "svgz"
            } else {
                "svg"
            };
            home.join("icons").join(format!("{id}.{extension}"))
        });
        let mut text = format!(
            "[Desktop Entry]\nType=Application\nName={}\n{}\nIcon={}\n",
            escape(name),
            exec_line(path),
            escape(
                artwork_path
                    .as_deref()
                    .and_then(Path::to_str)
                    .unwrap_or("application-x-executable")
            ),
        );

        if let Some(app_id) = app_id.or(remembered_class.as_deref()) {
            let _ = writeln!(text, "StartupWMClass={}", escape(app_id));
        }

        text.push_str("NoDisplay=false\n");

        Ok(Self {
            id,
            icon: Some("application-x-executable".into()),
            artwork,
            publication: Some(Publication {
                entry,
                text,
                artwork: artwork_path,
            }),
        })
    }

    /// Publishes artwork first so a newly visible entry can resolve its icon.
    pub fn install(self) -> io::Result<String> {
        if let Some(publication) = self.publication {
            if let Some((path, artwork)) = publication.artwork.zip(self.artwork) {
                AtomicWrite::new(path).write(&artwork)?;
            }

            AtomicWrite::new(publication.entry).write(publication.text.as_bytes())?;
        }

        Ok(self.id)
    }
}

// A local launcher gets a path-based ID. Its window may still identify
// itself by the original desktop file stem. Never infer a WM_CLASS.
fn remember_source_id(text: &mut String, desktop: &DesktopEntry) {
    let name = &desktop.id;
    if desktop.startup_wm_class.is_some()
        || desktop.pin_source_id.is_some()
        || !name.contains('.')
        || name
            .split('.')
            .any(|part| part.is_empty() || part.as_bytes()[0].is_ascii_digit())
    {
        return;
    }

    let hint = format!("X-Stilra-SourceId={name}\n");
    if text.len() + hint.len() > 1024 * 1024 {
        return;
    }

    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        offset += line.len();
        if crate::keyfile::group(line) == Some("Desktop Entry") {
            text.insert_str(offset, &hint);
            return;
        }
    }
}

fn exec_line(path: &str) -> String {
    let quoted = path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");

    format!("Exec={}", escape(&format!("\"{quoted}\"")))
}

/// Points the generated launcher `id` at the file that was renamed from `from` to
/// `to`. The ID stays, so the dock keeps the pin.
pub(crate) fn retarget(id: &str, from: &Path, to: &Path) -> io::Result<()> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "not a generated pin");
    let home = xdg::data_home().ok_or_else(invalid)?;
    let entry = home.join("applications").join(format!("{id}.desktop"));
    let mut text = String::new();
    stilra_sys::fs::open_regular(&entry)?
        .take(1024 * 1024)
        .read_to_string(&mut text)?;
    let old = exec_line(from.to_str().ok_or_else(invalid)?);

    if !text.lines().any(|line| line == old) {
        return Err(invalid());
    }

    let text = text.replacen(&old, &exec_line(to.to_str().ok_or_else(invalid)?), 1);
    AtomicWrite::new(entry).write(text.as_bytes())
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}
