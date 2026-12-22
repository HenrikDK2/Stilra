//! Plain-language summary of a failed file operation. The raw message (path and
//! system or tool text) still shows under it as secondary detail.

use files_ops::fileops::Kind;

/// What the user was doing, as the end of "Could not … ".
fn verb(kind: Kind) -> &'static str {
    match kind {
        Kind::Copy => "copy",
        Kind::Move => "move",
        Kind::Trash => "move to Trash",
        Kind::EmptyTrash => "empty Trash",
        Kind::Restore => "restore",
        Kind::Link => "create the link",
        Kind::Delete => "delete",
        Kind::Rename => "rename",
        Kind::Folder => "create the folder",
        Kind::File => "create the file",
        Kind::Extract => "extract the archive",
        Kind::Compress => "create the archive",
        Kind::Undo => "undo",
        Kind::Redo => "redo",
    }
}

/// The item a raw `"/path: error"` message names, if it starts with a path.
fn item(message: &str) -> Option<&str> {
    let (path, _) = message.split_once(": ")?;
    let name = path.strip_prefix('/').map(|_| path.rsplit('/').next())??;

    (!name.is_empty()).then_some(name)
}

/// Why it failed, from the errno or tool text in `message`.
fn reason(kind: Kind, message: &str) -> &'static str {
    let has = |needles: &[&str]| needles.iter().any(|needle| message.contains(needle));

    if has(&["Sharing couldn’t be stopped"]) {
        "Its sharing couldn't be stopped."
    } else if has(&["os error 13)", "os error 1)", "Permission denied"]) {
        "You don't have permission to change it."
    } else if has(&["os error 28)", "No space left"]) {
        "There isn't enough free space at the destination."
    } else if has(&["os error 30)", "Read-only file system"]) {
        "The destination is read-only."
    } else if has(&["os error 2)", "No such file"]) {
        "It was moved or deleted while the operation ran."
    } else if has(&["os error 36)", "File name too long"]) {
        "The name is too long for the destination."
    } else if has(&["os error 5)", "Input/output error"]) {
        "The drive reported a read or write error."
    } else if matches!(kind, Kind::Extract) || has(&["bsdtar", "tar:", "7z", "unzip", "zip:"]) {
        "The archive may be damaged, incomplete or in an unsupported format."
    } else {
        "The system reported an error."
    }
}

/// One or two short sentences: what could not be done to which item, and why.
pub(super) fn summary(kind: Kind, message: &str) -> String {
    let verb = verb(kind);
    let reason = reason(kind, message);

    match item(message) {
        Some(name) => format!("Could not {verb} “{name}”. {reason}"),
        None => format!("Could not {verb}. {reason}"),
    }
}

impl super::Dialog {
    /// Another sentence after an error's plain summary.
    pub fn add_to_summary(&mut self, line: &str) {
        if let Self::Error { human, .. } = self {
            human.push(' ');
            human.push_str(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_tool_text_becomes_a_plain_reason() {
        let text = summary(
            Kind::Extract,
            "/home/u/broken.zip: bsdtar: Error exit delayed from previous errors.",
        );

        assert_eq!(
            text,
            "Could not extract the archive “broken.zip”. The archive may be damaged, \
             incomplete or in an unsupported format."
        );
    }

    #[test]
    fn errno_maps_to_a_reason_and_names_the_item() {
        let text = summary(Kind::Copy, "/srv/a/b.txt: Permission denied (os error 13)");

        assert_eq!(
            text,
            "Could not copy “b.txt”. You don't have permission to change it."
        );
    }

    #[test]
    fn a_shared_folder_that_stays_says_why() {
        let error = "/home/u/Photos: Sharing couldn’t be stopped. Samba couldn’t confirm it.";

        assert_eq!(
            summary(Kind::Trash, error),
            "Could not move to Trash “Photos”. Its sharing couldn't be stopped."
        );
    }

    #[test]
    fn messages_without_a_path_still_read() {
        assert_eq!(
            summary(Kind::Move, "something odd"),
            "Could not move. The system reported an error."
        );
        assert!(summary(Kind::Copy, "x: No space left on device (os error 28)").contains("space"));
    }
}
