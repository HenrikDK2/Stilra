//! Native file-picker dialog state, filtering, save-name editor, and hit-testing.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

use std::path::{Path, PathBuf};

use files_core::Kind;
use files_dialogs::{dialog::Layer, layout::Layout};
use stilra_app::ui::{
    Brush, Rect, Text, TextEdit,
    interact::State,
    text::Style,
    widgets::{DialogActions, Dropdown, Modal},
};

use stilra_desktop_entries::MimeGlobs;
use stilra_desktop_picker::file_picker::{Mode, PickerRequest};

mod pointer;
pub mod save;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Footer(usize),
    Filter,
    Option(usize),
    Page(i32),
    Replace(usize),
}

pub enum PointerTarget {
    Text,
    Outside,
    Captured(Option<Target>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    List,
    Name,
    Filter,
    Cancel,
    Submit,
}

pub struct Check {
    pub generation: u64,
    pub filter: usize,
    pub selection: Vec<PathBuf>,
}

pub struct Picker {
    pub checking: Option<Check>,
    pub request: PickerRequest,
    mime: Option<MimeGlobs>,
    pub filter: usize,
    pub menu: Option<usize>,
    pub page_scroll: f64,
    pub focus: Focus,
    pub save: Option<save::Save>,
    pub buttons: [Rect; 2],
    pub dropdown: Option<(Rect, Dropdown)>,
    pub result: Vec<PathBuf>,
}

impl Picker {
    pub fn new(request: PickerRequest) -> Self {
        let mime = request
            .types
            .iter()
            .any(|kind| kind.uses_mime())
            .then(MimeGlobs::installed);
        let filter = request.filter.min(request.types.len());
        let save = (request.mode == Mode::SaveFile).then(|| save::Save::new(&request.name));

        Self {
            checking: None,
            request,
            mime,
            filter,
            menu: None,
            page_scroll: 0.,
            focus: if save.is_some() {
                Focus::Name
            } else {
                Focus::List
            },
            save,
            buttons: [Rect::new(0, 0, 0, 0); 2],
            dropdown: None,
            result: Vec::new(),
        }
    }

    pub fn tab(&mut self, reverse: bool, enabled: bool) {
        use Focus::*;
        let order = [List, Name, Filter, Cancel, Submit];
        let mut index = self.focus as usize;
        let step = if reverse { order.len() - 1 } else { 1 };
        loop {
            index = (index + step) % order.len();
            match order[index] {
                Name if self.save.is_none() => continue,
                Filter if self.request.types.is_empty() => continue,
                Submit if !enabled => continue,
                next => {
                    self.focus = next;
                    return;
                }
            }
        }
    }

    pub fn mode(&self) -> Mode {
        self.request.mode
    }

    pub fn active_edit(&mut self) -> Option<&mut TextEdit> {
        if self.focus != Focus::Name || self.menu.is_some() || self.modal() {
            return None;
        }

        self.save.as_mut().map(save::Save::text_edit)
    }

    pub fn text_changed(&mut self) -> Option<u64> {
        self.save.as_mut()?.changed()
    }

    pub fn cancel_save_check(&mut self) -> Option<u64> {
        self.save.as_mut()?.cancel_check()
    }

    fn label(&self, index: usize) -> &str {
        index.checked_sub(1).map_or("All supported files", |index| {
            &self.request.types[index].label
        })
    }

    pub fn accepts(&self, path: &Path) -> bool {
        let name = path.file_name().map(|name| name.to_string_lossy());
        let mime = self
            .mime
            .as_ref()
            .and_then(|globs| globs.lookup(name.as_deref()?));
        match self.filter.checked_sub(1) {
            Some(index) => self.request.types[index].accepts(path, mime),
            None => {
                self.request.types.is_empty()
                    || self
                        .request
                        .types
                        .iter()
                        .any(|kind| kind.accepts(path, mime))
            }
        }
    }

    pub fn visible(&self, name: &Path, kind: Kind) -> bool {
        kind == Kind::Directory
            || kind == Kind::Link
            || (kind == Kind::File && !self.mode().directories_only() && self.accepts(name))
    }

    pub fn paint_status(&self, brush: &mut Brush, footer: Rect, message: &str) {
        if message.is_empty() {
            return;
        }

        let right = self.dropdown.map_or(self.buttons[0].x, |(area, _)| area.x);
        let left = footer.x + 12;
        let area = Rect::new(left, footer.bottom() - 40, (right - left - 8).max(0), 32);
        brush.label_left(message, Style::new(12, 500), area, brush.theme.danger);
    }

    fn footer_focus(&self, header_edit: bool) -> Option<Focus> {
        (!header_edit && !self.modal()).then_some(self.focus)
    }

    pub fn paint(
        &mut self,
        brush: &mut Brush,
        layout: Layout,
        enabled: bool,
        header_edit: bool,
        tint: impl Fn(Target) -> f32,
    ) {
        let focus = self.footer_focus(header_edit);
        let footer = layout.footer;
        brush.separator(Rect::new(footer.x, footer.y, footer.width, 1));
        let row = Rect::new(
            footer.x + 12,
            footer.bottom() - 40,
            (footer.width - 24).max(0),
            32,
        );

        if let Some(save) = &mut self.save {
            save.paint(brush, layout, focus == Some(Focus::Name));
        }

        self.buttons = DialogActions::new(self.mode().label())
            .enabled(enabled)
            .focus(match focus {
                Some(Focus::Cancel) => Some(0),
                Some(Focus::Submit) => Some(1),
                _ => None,
            })
            .pointer_tint([tint(Target::Footer(0)), tint(Target::Footer(1))])
            .paint(brush, row);
        if self.request.types.is_empty() {
            return;
        }

        let right = self.buttons[0].x - 8;
        let width = brush
            .text
            .measure(self.label(self.filter), Style::new(13, 400))
            + 35;
        let width = width.min((right - row.x).max(0));
        let area = Rect::new(right - width, row.y, width, row.height);
        let dropdown = Dropdown::new(area, self.request.types.len() + 1)
            .in_menu(layout.full)
            .paged();
        dropdown.paint_feedback(
            brush,
            self.label(self.filter),
            State {
                selected: self.menu.is_some(),
                focus: focus == Some(Focus::Filter),
                ..State::default()
            },
            Some(tint(Target::Filter)),
        );

        if let Some(focus) = self.menu {
            dropdown.paint_menu_feedback(
                brush,
                focus,
                |index| State {
                    focus: focus == index,
                    ..State::default()
                },
                |index| self.label(index),
                |index| Some(tint(Target::Option(index))),
            );
        }

        self.dropdown = Some((area, dropdown));
    }

    /// Whether the Replace prompt is open over the view.
    pub fn modal(&self) -> bool {
        self.save.as_ref().is_some_and(|save| save.replacing())
    }

    /// A drag can move the prompt before the next painted footer arrives.
    pub fn reset_replace_hit(&self) {
        if let Some(save) = &self.save {
            save.reset_footer();
        }
    }

    pub fn drag_area(&self, text: &mut Text, bounds: Rect) -> Option<(Rect, Rect)> {
        let (card, _) = self.save.as_ref()?.replacement(text, bounds)?;
        Some((card, Modal::drag_heading(card)))
    }

    pub fn paint_modal(
        &self,
        brush: &mut Brush,
        bounds: Rect,
        dialog: Rect,
        layer: Layer,
        tint: impl Fn(Target) -> f32,
    ) {
        if let Some(save) = &self.save {
            save.paint_replace(
                brush,
                (bounds, dialog),
                [tint(Target::Replace(0)), tint(Target::Replace(1))],
                layer,
            );
        }
    }
}

#[cfg(test)]
mod tests;
