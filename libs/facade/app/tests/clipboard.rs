use stilra_app::{
    text_field::{ClipboardCommand, CopyStatus, key_parts},
    ui::{TextEdit, widgets::CopyFeedback},
    wl::KeyMods,
};

#[test]
fn caps_lock_shortcuts() {
    for mods in [KeyMods::CTRL, KeyMods::CTRL.with(KeyMods::CAPS)] {
        for (key, command) in [
            (b'C', ClipboardCommand::Copy),
            (b'X', ClipboardCommand::Cut),
            (b'V', ClipboardCommand::Paste),
        ] {
            for symbol in [key, key.to_ascii_lowercase()] {
                assert!(ClipboardCommand::for_key(symbol.into(), mods) == Some(command));
            }
        }

        for key in *b"aA" {
            let mut edit = TextEdit::new("all".into(), 0);
            assert!(key_parts(&mut edit, key.into(), None, mods));
            assert_eq!(edit.selected_text(), "all");
        }
    }
}

#[test]
fn feedback_follows_latest_copy_and_expires_once() {
    let mut status = CopyStatus::default();
    assert_eq!(status.deadline(), None);
    status.set(4, true, 10);
    assert_eq!(status.for_row(4), CopyFeedback::Copied);
    status.set(1, false, 20);
    assert_eq!(status.for_row(4), CopyFeedback::Idle);
    assert_eq!(status.feedback(), CopyFeedback::Failed);
    assert!(!status.expire(1_500_000_010));
    assert!(status.expire(1_500_000_020));
    assert!(!status.expire(1_500_000_021));
    assert_eq!(status.feedback(), CopyFeedback::Idle);
}
