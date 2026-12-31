//! Plain-language summary of a failed file operation. The raw message (path and
//! system or tool text) still shows under it as secondary detail.

use files_ops::fileops::{Answer, Kind};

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

/// Interpret only the cause supplied by the worker.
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
pub(super) fn summary(kind: Kind, source: Option<&std::path::Path>, message: &str) -> String {
    let verb = verb(kind);
    let reason = reason(kind, message);

    match source
        .and_then(std::path::Path::file_name)
        .map(|name| name.to_string_lossy())
    {
        Some(name) => format!("Could not {verb} “{name}”. {reason}"),
        None => format!("Could not {verb}. {reason}"),
    }
}

impl super::Dialog {
    pub fn error(
        kind: Kind,
        source: Option<&std::path::Path>,
        message: String,
        history: bool,
        elevate: Option<Kind>,
    ) -> Self {
        let mut dialog = Self::Error {
            human: summary(kind, source, &message),
            message: if let Some(path) = source {
                format!("{}: {message}", path.display())
            } else {
                message
            },
            history,
            focus: 0,
            elevate,
            all: false,
        };

        // Retry stays the default answer; the administrator action never is.
        let retry = dialog
            .choices()
            .iter()
            .position(|&(a, _)| a == Answer::Retry);

        if elevate.is_none()
            && let Some(index) = retry
            && let Self::Error { focus, .. } = &mut dialog
        {
            *focus = index;
        }

        dialog
    }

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
            Some("/home/u/broken.zip".as_ref()),
            "bsdtar: Error exit delayed from previous errors.",
        );

        assert_eq!(
            text,
            "Could not extract the archive “broken.zip”. The archive may be damaged, \
             incomplete or in an unsupported format."
        );
    }

    #[test]
    fn errno_maps_to_a_reason_and_names_the_item() {
        let text = summary(
            Kind::Copy,
            Some("/srv/a/b.txt".as_ref()),
            "Permission denied (os error 13)",
        );

        assert_eq!(
            text,
            "Could not copy “b.txt”. You don't have permission to change it."
        );
    }

    #[test]
    fn a_shared_folder_that_stays_says_why() {
        let error = "Sharing couldn’t be stopped. Samba couldn’t confirm it.";

        assert_eq!(
            summary(Kind::Trash, Some("/home/u/Photos".as_ref()), error),
            "Could not move to Trash “Photos”. Its sharing couldn't be stopped."
        );
    }

    #[test]
    fn messages_without_a_path_still_read() {
        assert_eq!(
            summary(Kind::Move, None, "something odd"),
            "Could not move. The system reported an error."
        );
        assert!(
            summary(Kind::Copy, None, "x: No space left on device (os error 28)").contains("space")
        );
    }
}

#[test]
fn filename_cannot_supply_error_reason() {
    assert_eq!(
        summary(
            Kind::Copy,
            Some("/tmp/foo: No space left".as_ref()),
            "No such file or directory (os error 2)"
        ),
        "Could not copy “foo: No space left”. It was moved or deleted while the operation ran."
    );
}
