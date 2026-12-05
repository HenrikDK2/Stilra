use std::path::PathBuf;

use stilra_os::file_uri::{decode, encode_path};

/// One local GTK bookmark and its optional custom label.
///
/// ```
/// let bookmarks = files_core::bookmarks::parse("file:///tmp/Work My work\n");
/// assert_eq!(bookmarks[0].label.as_deref(), Some("My work"));
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bookmark {
    pub target: PathBuf,
    pub label: Option<String>,
}

/// Parses the local bookmark rows used by the sidebar.
pub fn parse(source: &str) -> Vec<Bookmark> {
    source.lines().filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Bookmark> {
    let (uri, label) = line.split_once(' ').unwrap_or((line, ""));

    Some(Bookmark {
        target: decode(uri)?,
        label: (!label.is_empty()).then(|| label.to_owned()),
    })
}

/// Writes local bookmarks in GTK format.
pub fn format(bookmarks: &[Bookmark]) -> String {
    let mut result = String::new();

    for bookmark in bookmarks.iter().filter(|item| item.target.is_absolute()) {
        result.push_str("file://");
        result.push_str(&encode_path(&bookmark.target));

        if let Some(label) = &bookmark.label {
            result.push(' ');
            result.push_str(&label.replace(['\n', '\r'], " "));
        }

        result.push('\n');
    }

    result
}
