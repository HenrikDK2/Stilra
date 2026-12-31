use crate::{
    DesktopEntry, Locale, application_dirs,
    pin_record::{self, Identity},
    read_app_image_icon,
};
use std::{
    fmt::Write as _,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read},
    os::unix::fs::{FileExt, PermissionsExt},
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
    publication: Option<Box<Publication>>,
}

struct Publication {
    /// The program to make executable, as it was when the user pinned it.
    grant: Option<(PathBuf, Identity)>,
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

            let publication = (!installed).then(|| {
                Box::new(Publication {
                    grant: None,
                    entry,
                    text,
                    artwork: None,
                })
            });

            return Ok(Self {
                icon: desktop.icon.or_else(|| Some(name.to_string())),
                id: if installed { name.to_owned() } else { id },
                artwork: None,
                publication,
            });
        }

        // Pinning a program is the wish to run it: `install` makes it executable.
        // A document that lacks the permission is refused.
        let executable = metadata.permissions().mode() & 0o111 != 0;

        if !executable && !is_program(&file) {
            return Err(invalid());
        }

        let identity = Identity::from_metadata(&metadata);
        let grant = (!executable).then(|| (path.clone(), identity));

        let app_image = crate::is_app_image(&path) || crate::has_app_image_header(&path);
        let remembered_class = (app_id.is_none() && app_image)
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

        text.push_str(&pin_record::line(identity));

        Ok(Self {
            id,
            icon: Some("application-x-executable".into()),
            artwork,
            publication: Some(Box::new(Publication {
                grant,
                entry,
                text,
                artwork: artwork_path,
            })),
        })
    }

    /// Makes the pinned program executable, then publishes the artwork first so a
    /// newly visible entry can resolve its icon. This is the only step that grants
    /// the permission.
    pub fn install(self) -> io::Result<String> {
        if let Some(publication) = self.publication {
            if let Some((path, identity)) = &publication.grant {
                allow_start(path, *identity).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!("Cannot make {} executable: {error}", path.display()),
                    )
                })?;
            }

            if let Some((path, artwork)) = publication.artwork.zip(self.artwork) {
                AtomicWrite::new(path).write(&artwork)?;
            }

            AtomicWrite::new(publication.entry).write(publication.text.as_bytes())?;
        }

        Ok(self.id)
    }
}

fn is_program(file: &std::fs::File) -> bool {
    let mut header = [0; 4];

    file.read_exact_at(&mut header, 0).is_ok()
        && (header == *b"\x7fELF" || header.starts_with(b"#!"))
}

/// Adds the owner's execute bit, unless the file is no longer the one pinned.
fn allow_start(path: &Path, pinned: Identity) -> io::Result<()> {
    let file = stilra_sys::fs::open_regular(path)?;
    let info = file.metadata()?;

    if Identity::from_metadata(&info) != pinned {
        return Err(io::Error::other(
            "the file changed while it was being pinned",
        ));
    }

    let mut permissions = info.permissions();
    permissions.set_mode(permissions.mode() | 0o100);
    file.set_permissions(permissions)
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

pub(crate) fn exec_line(path: &str) -> String {
    let quoted = path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");

    format!("Exec={}", escape(&format!("\"{quoted}\"")))
}

fn escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}
