use super::{EditTarget, PathBar};
use crate::app::{filter::Filter, ops_ui::Operations, picker::Picker, sidebar::bookmarks::Editor};
use stilra_app::ui::TextEdit;

pub(super) fn active_edit<'a>(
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
