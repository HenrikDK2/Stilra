//! File type icons by name: category, MIME type and freedesktop icon-name chain.

use super::{MimeGlobs, dirs};
use std::{fs, os::unix::ffi::OsStrExt, path::Path};
use stilra_os::archive;

/// Coarse kind of a file, used to pick a built-in glyph when no theme art exists.
///
/// ```text
/// use stilra_desktop::{FileCategory, file_category};
/// assert_eq!(file_category("backup.TAR.GZ"), FileCategory::Archive);
/// assert_eq!(file_category(".zip"), FileCategory::Other);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileCategory {
    Archive,
    Video,
    Audio,
    Image,
    Text,
    Executable,
    Other,
}

/// Names that carry no extension but are plain text by convention.
const TEXT_NAMES: &[&str] = &[
    "authors",
    "changelog",
    "contributing",
    "copying",
    "copyright",
    "credits",
    "install",
    "licence",
    "license",
    "maintainers",
    "news",
    "notice",
    "patents",
    "readme",
    "todo",
];

const VIDEO: &[&str] = &[
    "mkv", "mp4", "m4v", "webm", "avi", "mov", "wmv", "flv", "mpg", "mpeg", "ogv", "3gp",
];
const AUDIO: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "wav", "m4a", "aac", "wma", "aif", "aiff", "mid",
];
const IMAGE: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "tif", "tiff", "ico", "avif", "heic",
];
const TEXT: &[&str] = &[
    "txt", "md", "log", "ini", "cfg", "conf", "json", "yaml", "yml", "toml", "xml", "csv", "py",
    "rs", "sh", "bash", "js", "ts", "c", "h", "cpp", "hpp", "go", "java", "html", "css", "nix",
    "lua", "rb", "pl", "php", "sql", "crt", "pem", "key", "service",
];
const EXECUTABLE: &[&str] = &["exe", "msi", "bat", "cmd", "com", "appimage", "run"];

/// Category from the file name alone, without the MIME database.
pub fn file_category(name: &str) -> FileCategory {
    if is_archive_name(name) {
        return FileCategory::Archive;
    }

    let Some((stem, extension)) = name.rsplit_once('.') else {
        return known_name(name);
    };

    if stem.is_empty() {
        return FileCategory::Other;
    }

    let extension = extension.to_ascii_lowercase();
    let listed = |list: &[&str]| list.contains(&extension.as_str());

    if listed(VIDEO) {
        FileCategory::Video
    } else if listed(AUDIO) {
        FileCategory::Audio
    } else if listed(IMAGE) {
        FileCategory::Image
    } else if listed(EXECUTABLE) {
        FileCategory::Executable
    } else if listed(TEXT) {
        FileCategory::Text
    } else {
        FileCategory::Other
    }
}

fn known_name(name: &str) -> FileCategory {
    if is_known_text_name(name) {
        FileCategory::Text
    } else {
        FileCategory::Other
    }
}

fn is_known_text_name(name: &str) -> bool {
    TEXT_NAMES
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// Archive by suffix, in agreement with the extractor's suffix list.
/// A name that is only a suffix (`.zip`) has no stem and is not an archive.
fn is_archive_name(name: &str) -> bool {
    let path = Path::new(name);

    if archive::Format::from_suffix(path).is_none() {
        return false;
    }

    // `stem` falls back to a literal when nothing precedes the suffix; a real
    // stem is a slice of `name` itself.
    let stem = archive::stem(path).as_bytes();

    stem.as_ptr() == name.as_bytes().as_ptr()
}

/// A file's MIME type, theme icon names (most specific first) and category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileType {
    pub mime: Option<String>,
    pub icons: Vec<String>,
    pub category: FileCategory,
}

fn category_of_mime(mime: &str) -> FileCategory {
    let (top, subtype) = mime.split_once('/').unwrap_or((mime, ""));

    match top {
        "video" => FileCategory::Video,
        "audio" => FileCategory::Audio,
        "image" => FileCategory::Image,
        "text" => FileCategory::Text,
        _ if subtype.contains("executable")
            || subtype.contains("msdownload")
            || subtype.contains("msdos-program")
            || subtype == "x-msi"
            || subtype == "x-dosexec"
            || subtype.contains("appimage") =>
        {
            FileCategory::Executable
        }

        _ if subtype.contains("zip")
            || subtype.contains("tar")
            || subtype.contains("7z")
            || subtype.contains("rar")
            || subtype.contains("compress")
            || subtype.contains("archive") =>
        {
            FileCategory::Archive
        }

        _ if subtype.contains("json")
            || subtype.contains("xml")
            || subtype.contains("shellscript")
            || subtype.contains("javascript")
            || subtype.contains("yaml") =>
        {
            FileCategory::Text
        }

        _ => FileCategory::Other,
    }
}

impl MimeGlobs {
    /// The `<generic-icon>` (or explicit `<icon>`) names of a MIME type's XML.
    ///
    /// ```text
    /// assert!(stilra_desktop::MimeGlobs::generic_icon("../x/y").is_none());
    /// ```
    pub fn generic_icon(mime: &str) -> Option<String> {
        let (top, subtype) = mime.split_once('/')?;

        if [top, subtype]
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
            || subtype.contains('/')
        {
            return None;
        }

        dirs::mime_dirs().into_iter().find_map(|dir| {
            let xml = fs::read_to_string(dir.join(top).join(format!("{subtype}.xml"))).ok()?;
            icon_attribute(&xml, "<generic-icon")
        })
    }

    /// Freedesktop icon names for `mime`: `type-subtype`, then the type's
    /// `<generic-icon>`, then `<top>-x-generic`.
    pub fn icon_names(mime: &str, generic: Option<&str>) -> Vec<String> {
        let mut names = vec![mime.replace('/', "-")];

        for name in executable_names(mime)
            .iter()
            .map(|name| (*name).to_owned())
            .chain(generic.map(str::to_owned))
            .chain(
                mime.split_once('/')
                    .map(|(top, _)| format!("{top}-x-generic")),
            )
        {
            // perf-ok: bounded, a few candidate icon names.
            if !names.contains(&name) {
                names.push(name);
            }
        }

        names
    }

    /// Resolves a file name to its type and icon names. Reads the MIME XML for
    /// `<generic-icon>`, so call this on a worker, never while painting.
    pub fn file_type(&self, name: &str) -> FileType {
        let mime = self
            .lookup(name)
            .map(str::to_owned)
            .or_else(|| is_known_text_name(name).then(|| "text/plain".to_owned()));
        let by_name = file_category(name);

        let Some(mime) = mime else {
            return FileType {
                mime: None,
                icons: Vec::new(),
                category: by_name,
            };
        };

        let generic = Self::generic_icon(&mime);

        let category = if by_name == FileCategory::Archive {
            by_name
        } else {
            match category_of_mime(&mime) {
                FileCategory::Other => by_name,
                category => category,
            }
        };

        FileType {
            icons: Self::icon_names(&mime, generic.as_deref()),
            mime: Some(mime),
            category,
        }
    }
}

/// Theme names for Windows programs and installers. Current shared-mime-info
/// types `.exe` as `vnd.microsoft.portable-executable`, which themes have no
/// art for, so the legacy names themes still ship come before the generic one.
fn executable_names(mime: &str) -> &'static [&'static str] {
    match mime {
        "application/x-msi" => &[
            "application-x-msi",
            "application-x-ms-dos-executable",
            "application-x-msdownload",
            "application-x-executable",
        ],
        "application/vnd.microsoft.portable-executable"
        | "application/x-msdownload"
        | "application/x-dosexec"
        | "application/x-ms-dos-executable"
        | "application/x-msdos-program" => &[
            "application-x-ms-dos-executable",
            "application-x-msdownload",
            "application-x-executable",
        ],
        _ => &[],
    }
}

fn icon_attribute(xml: &str, tag: &str) -> Option<String> {
    let rest = xml.split_once(tag)?.1;
    let element = rest.split_once('>')?.0;
    let value = element.split_once("name=\"")?.1.split_once('"')?.0;

    (!value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.+".contains(&byte)))
    .then(|| value.to_owned())
}
