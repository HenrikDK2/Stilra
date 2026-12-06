use crate::{DesktopEntry, Locale, application_dirs, read_app_image_icon};
use std::{
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use stilra_os::{AtomicWrite, xdg};

/// A local app validated for pinning. Prepare and install it on a worker.
/// ```no_run
/// let pin = stilra_desktop::DroppedApp::prepare("Editor.AppImage".as_ref())?;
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
    /// Validates a launcher or executable without running or installing it.
    pub fn prepare(path: &Path) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "expected a local app");
        let path = path.canonicalize()?;
        let metadata = fs::metadata(&path)?;

        if !metadata.is_file() {
            return Err(invalid());
        }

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
            File::open(&path)?
                .take(1024 * 1024 + 1)
                .read_to_string(&mut text)?;

            if text.len() > 1024 * 1024 {
                return Err(invalid());
            }

            let desktop = DesktopEntry::parse(name, &text, &Locale::default())
                .filter(|entry| !entry.hidden && entry.command(&[]).is_some())
                .ok_or_else(invalid)?;
            let installed = name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
                && application_dirs().iter().any(|dir| {
                    dir.join(format!("{name}.desktop"))
                        .canonicalize()
                        .ok()
                        .as_ref()
                        == Some(&path)
                });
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

        let path = path.to_str().ok_or_else(invalid)?;
        let artwork = read_app_image_icon(&File::open(path)?, 2 * 1024 * 1024);
        let artwork_path = artwork.as_ref().map(|bytes| {
            let extension = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                "png"
            } else {
                "svg"
            };
            home.join("icons").join(format!("{id}.{extension}"))
        });
        let escaped_path = path
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%");
        let mut text = format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec={}\nIcon={}\n",
            escape(name),
            escape(&format!("\"{escaped_path}\"")),
            escape(
                artwork_path
                    .as_deref()
                    .and_then(Path::to_str)
                    .unwrap_or("application-x-executable")
            ),
        );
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

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}
