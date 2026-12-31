#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{EditTarget, PathBar, active_edit};
use files_dialogs::Operations;
use files_picker::Picker;
use files_sidebar::bookmarks::Editor;
use files_view::filter::Filter;
use stilra_app::ui::TextEdit;
use stilra_desktop_picker::file_picker::{Mode, PickerRequest};

#[test]
fn save_editor_follows_existing_bookmark_path_and_filter_precedence() {
    let mut request = PickerRequest::files(".", vec![]);
    request.mode = Mode::SaveFile;
    request.name = "saved.txt".into();
    let mut picker = Picker::new(request);
    let mut ops = Operations::default();
    let mut bookmarks = Editor::default();
    let mut path = PathBar::default();
    let mut filter = Filter::default();
    let mut target = |bookmarks: &mut Editor, path: &mut PathBar, filter: &mut Filter| {
        active_edit(&mut ops, bookmarks, path, filter, Some(&mut picker)).map(|(target, _)| target)
    };

    assert!(matches!(
        target(&mut bookmarks, &mut path, &mut filter),
        Some(EditTarget::Save)
    ));
    filter.query = Some(TextEdit::new("filter".into(), 0));
    assert!(matches!(
        target(&mut bookmarks, &mut path, &mut filter),
        Some(EditTarget::Filter)
    ));
    path.edit = Some(TextEdit::new("path".into(), 0));
    assert!(matches!(
        target(&mut bookmarks, &mut path, &mut filter),
        Some(EditTarget::Path)
    ));
    bookmarks.rename = Some(("bookmark".into(), TextEdit::new("bookmark".into(), 0)));
    assert!(matches!(
        target(&mut bookmarks, &mut path, &mut filter),
        Some(EditTarget::Bookmark)
    ));

    bookmarks.rename = None;
    path.edit = None;
    filter.query = None;
    let (target, edit) = active_edit(
        &mut ops,
        &mut bookmarks,
        &mut path,
        &mut filter,
        Some(&mut picker),
    )
    .unwrap();
    assert!(matches!(target, EditTarget::Save));
    assert_eq!(edit.value(), "saved.txt");
    assert!(stilra_app::text_field::advance(edit, true, 1).0.is_some());
}
