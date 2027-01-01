#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{Decision, Dialog, Kind, Layout, Operations, Target, checkbox, modal};
use stilra_app::{
    ui::{Scale, Shapes, Text, Theme, Widgets, widgets::Modal},
    wl::Size,
};

fn narrow() -> Layout {
    Layout::initial(Size::new(640, 420), 400, Default::default(), None, None)
}

#[test]
fn trash_shades_window_chrome_and_hits_cancel_over_sidebar() {
    let layout = narrow();
    let mut text = Text::hermetic();
    let mut ops = Operations::default();
    ops.sheet = true;
    ops.confirmation = Some(Dialog::empty_trash());
    let card = ops.dialog_card(layout, &mut text).unwrap();
    assert_eq!(card.center(), layout.full.center());
    assert_eq!(card.height, 148);
    let [cancel, accept] = Modal::at(card, 1).buttons();
    assert!(
        layout
            .sidebar
            .contains(cancel.center().0, cancel.center().1)
    );
    for (rect, choice) in [(cancel, Decision::Cancel), (accept, Decision::Accept)] {
        let (x, y) = rect.center();
        assert!(ops.pointer_target(layout, Some(card), x, y) == Some(Target::Confirm(choice)));
    }
    assert!(ops.pointer_target(layout, Some(card), 4, 4).is_none());
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = layout.full.scaled(scale);
        for separate in [false, true] {
            let mut pixels = vec![0xffffffff; (bounds.width * bounds.height) as usize];
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                layout.full,
                scale,
                |brush| {
                    ops.paint_sheet(brush, layout, separate, &|_| 0.);
                },
            );
            let sample =
                |x, y| pixels[(scale.physical(y) * bounds.width + scale.physical(x)) as usize];
            let dim = sample(10, 10);
            assert_ne!(dim, 0xffffffff);
            for (x, y) in [(10, 200), (625, 200), (320, 410)] {
                assert_eq!(sample(x, y), dim);
            }
            assert_eq!(sample(320, 210) == dim, separate);
        }
    }
}

#[test]
fn destructive_confirmations_start_on_cancel_and_require_a_deliberate_choice() {
    for mut dialog in [
        Dialog::empty_trash(),
        Dialog::delete(Box::new(super::Job::new(
            Kind::Delete,
            vec!["report".into()],
            None,
        ))),
        Dialog::elevate(true, 4),
    ] {
        let confirm = dialog.confirm_mut().unwrap();
        assert_eq!(confirm.key(28), Some(Decision::Cancel));
        assert_eq!(confirm.key(15), None);
        assert_eq!(confirm.key(28), Some(Decision::Accept));
        assert_eq!(confirm.key(1), Some(Decision::Cancel));
    }
}

#[test]
fn permission_actions_and_checkbox_fit_the_minimum_window() {
    let layout = narrow();
    let mut text = Text::hermetic();
    let mut ops = Operations::default();
    ops.sheet = true;
    ops.dialog = Some(Dialog::error(
        Kind::Trash,
        None,
        "permission denied ".repeat(50),
        false,
        Some(Kind::Trash),
    ));
    let card = ops.dialog_card(layout, &mut text).unwrap();
    let dialog = ops.visible_dialog().unwrap();
    let buttons = modal::answers(card, dialog);
    assert_eq!(buttons.len(), 4);
    assert!(card.height < layout.full.height);
    assert!(checkbox(card).bottom() < buttons[0].y);
    for (button, &(answer, _)) in buttons.iter().zip(dialog.choices()) {
        assert_eq!(button.intersection(card.inset(24)), *button);
        let (x, y) = button.center();
        assert!(ops.pointer_target(layout, Some(card), x, y) == Some(Target::Answer(answer)));
    }
}

#[test]
fn type_mismatch_conflict_never_prefocuses_replace_or_applies_to_all() {
    use std::time::{Duration, SystemTime};

    use files_ops::fileops::{Answer, Details};
    use stilra_os_files::file_tree::Stage;

    let dir = Stage::with_prefix(&std::env::temp_dir(), ".files-dialog-h47-").unwrap();
    let existing_dir = dir.path().join("existing_dir");
    let incoming_file = dir.path().join("incoming_file");
    std::fs::create_dir(&existing_dir).unwrap();
    let file = std::fs::File::create(&incoming_file).unwrap();
    let existing_mtime = std::fs::symlink_metadata(&existing_dir)
        .unwrap()
        .modified()
        .unwrap_or_else(|_| SystemTime::now());
    file.set_modified(existing_mtime + Duration::from_secs(60))
        .unwrap();

    let details = Box::new(Details {
        destination: existing_dir.clone(),
        existing: std::fs::symlink_metadata(&existing_dir).unwrap(),
        incoming: std::fs::symlink_metadata(&incoming_file).unwrap(),
        same_file: false,
        replace_allowed: true,
        existing_preview: None,
        incoming_preview: None,
        other_conflicts: 0,
    });
    assert!(details.type_mismatch());
    assert!(details.newer());

    let mut dialog = Dialog::conflict(details);
    assert!(dialog.selected() == Some(Answer::Skip));
    if let Dialog::Conflict { all, .. } = &mut dialog {
        *all = true;
    }
    assert_eq!(dialog.all(), None);
}
