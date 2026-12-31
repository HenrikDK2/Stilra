use super::{EditTarget, PathBar};
use files_dialogs::Operations;
use files_picker::Picker;
use files_sidebar::bookmarks::Editor;
use files_view::filter::Filter;
use stilra_app::ui::TextEdit;

pub fn active_edit<'a>(
    ops: &'a mut Operations,
    bookmarks: &'a mut Editor,
    path: &'a mut PathBar,
    filter: &'a mut Filter,
    picker: Option<&'a mut Picker>,
) -> Option<(EditTarget, &'a mut TextEdit)> {
    if ops.captures_text_keys() {
        return ops.text_edit().map(|edit| (EditTarget::Operation, edit));
    }

    if let Some((_, edit)) = &mut bookmarks.rename {
        return Some((EditTarget::Bookmark, edit));
    }

    if let Some(edit) = &mut path.edit {
        return Some((EditTarget::Path, edit));
    }

    if let Some(edit) = &mut filter.query {
        return Some((EditTarget::Filter, edit));
    }

    picker?.active_edit().map(|edit| (EditTarget::Save, edit))
}
