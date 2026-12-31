//! Path bar state, breadcrumb layout/paint, and active text-edit routing.

pub mod crumbs;
pub mod edit;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use files_ops::loader::PathQuery;
use stilra_app::ui::{
    Brush, IconKind, Rect, Scale, TextEdit,
    text::{Style, Text},
    widgets::{Breadcrumb, Crumb, TextField},
};

pub use edit::active_edit;

#[derive(Default)]
pub struct PathBar {
    pub edit: Option<TextEdit>,
    pub failed: bool,
    pub request: u64,
    pub attempted_completion: bool,
    pub needs_frame: bool,
    pub crumbs: Breadcrumb<PathBuf>,
}

const ENTRY_STYLE: Style = Style::new(14, 450);

impl PathBar {
    pub fn edit(&mut self, path: &Path) {
        self.crumbs.clear_pointer();
        self.invalidate_completion();
        let mut edit = TextEdit::new(path.to_string_lossy().into_owned(), 0);
        edit.end();
        self.edit = Some(edit);
        self.failed = false;
    }

    #[inline]
    pub fn invalidate_completion(&mut self) {
        self.request = self.request.wrapping_add(1);
        self.attempted_completion = false;
    }

    /// Try plain Tab once per edited prefix. The next Tab can still leave
    /// the editor, including when a match is ambiguous or the disk is slow.
    pub fn can_complete(&self, current: &Path) -> bool {
        !self.attempted_completion
            && self.edit.as_ref().is_some_and(|edit| {
                let value = edit.value();
                !files_network_ui::is_address(value)
                    && !matches!(value.rsplit('/').next(), Some("" | "." | ".."))
                    && value != current.to_string_lossy()
            })
    }

    #[inline]
    pub fn query_active(&self, query: &PathQuery) -> bool {
        self.request == query.request
            && self
                .edit
                .as_ref()
                .is_some_and(|edit| edit.value() == query.value)
    }

    #[inline]
    pub fn drop_target(&self, x: i32, y: i32) -> Option<(Rect, &Path)> {
        if self.edit.is_some() {
            return None;
        }

        self.crumbs
            .hit_region(x, y)
            .map(|(area, path)| (area, path.as_path()))
    }

    pub fn layout(&mut self, area: Rect, path: &Path, text: &mut Text, scale: Scale) {
        crumbs::layout(
            self,
            area,
            path,
            stilra_os_api::xdg::home().as_deref(),
            text,
            scale,
        );
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        (area, filter, focused): (Rect, Option<&TextEdit>, bool),
        (now, drop): (u64, Option<Rect>),
    ) {
        if let Some(edit) = self.edit.as_ref().or(filter) {
            let invalid = self.failed && self.edit.is_some();

            let placeholder = if self.edit.is_some() {
                ""
            } else {
                "Filter files…"
            };
            TextField::new(area)
                .card()
                .rounded(9, 6)
                .style(ENTRY_STYLE)
                .placeholder(placeholder)
                .error(invalid)
                .paint(brush, edit, focused);
        } else {
            self.crumbs.paint(brush, now, drop);
        }
    }

    #[inline]
    pub fn moving(&self, now: u64) -> bool {
        self.crumbs.moving(now)
    }
}

#[derive(Clone, Copy)]
pub enum EditTarget {
    Properties(u64),
    OpenWith,
    Operation,
    Bookmark,
    Path,
    Filter,
    Save,
    Network,
}
