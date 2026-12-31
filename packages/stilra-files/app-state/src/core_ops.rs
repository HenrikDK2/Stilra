//! Core `App<D>` state primitives shared across all controller crates.

use std::path::PathBuf;

use files_core::Kind;
use stilra_app::ui::{Rect, TextEdit};

use crate::{App, input::HeaderAmounts};

impl<D: 'static> App<D> {
    pub fn report(&mut self, message: String) {
        stilra_log::warn!("app", "{message}");
        self.status = message;
        self.damage.add(self.layout.footer);
    }

    #[inline]
    pub fn modal_open(&self) -> bool {
        self.ops.modal()
            || self.flash.open()
            || self.picker.as_ref().is_some_and(|picker| picker.modal())
    }

    #[inline]
    pub fn sidebar_edge(&self) -> i32 {
        let room = self.view_size.width as i32 - files_sidebar::LIST_MIN;
        self.sidebar
            .width
            .min(room)
            .clamp(*files_sidebar::WIDTHS.start(), *files_sidebar::WIDTHS.end())
    }

    pub fn row_path(&self, index: usize) -> Option<(PathBuf, Kind)> {
        let entries = &self.list.entries;
        let id = *entries.visible().get(index)?;
        Some((entries.path(self.current(), id)?, entries.kind(id)?))
    }

    #[inline]
    pub fn renaming(&self) -> Option<(usize, &TextEdit)> {
        let name = self.ops.name.as_ref()?;
        Some((name.row(&self.list.entries)?, &name.edit))
    }

    #[inline]
    pub fn is_renaming(&self) -> bool {
        self.ops.name.is_some()
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        if self.input.sidebar_focused {
            return Vec::new();
        }

        let entries = &self.list.entries;
        entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| entries.selected(id))
            .filter_map(|id| entries.path(self.current(), id))
            .collect()
    }

    #[inline]
    pub fn list_focus(&self) -> Option<usize> {
        if self.input.keyboard_navigation()
            && !self.input.sidebar_focused
            && self.pathbar.edit.is_none()
            && self.filter.query.is_none()
        {
            self.list.cursor
        } else {
            None
        }
    }

    #[inline]
    pub fn sync_sharing_menu(&mut self) {
        self.sidebar.sharing_menu = self.picker.is_none() && !self.ops.picking_folder();
    }

    #[inline]
    pub fn cancel_save_check(&mut self) {
        if let Some(token) = self
            .picker
            .as_mut()
            .and_then(files_picker::Picker::cancel_save_check)
        {
            self.lanes.cancel(token);
        }
    }

    #[inline]
    pub fn marquee_rect(&self) -> Option<Rect> {
        self.input.marquee.as_ref()?.rect()
    }

    #[inline]
    pub fn reset_thumbnails(&mut self) {
        self.thumbnails.reset();
        self.damage.add(self.layout.list.area());
    }

    #[inline]
    pub fn header_button_enabled(&self, button: files_dialogs::layout::HeaderButton) -> bool {
        let history = &self.navigation.history;
        match button {
            files_dialogs::layout::HeaderButton::Back => history.back().is_some(),
            files_dialogs::layout::HeaderButton::Forward => history.forward().is_some(),
            files_dialogs::layout::HeaderButton::Up => history.path().parent().is_some(),
            files_dialogs::layout::HeaderButton::Search
            | files_dialogs::layout::HeaderButton::Minimize
            | files_dialogs::layout::HeaderButton::Close => true,
        }
    }

    #[inline]
    pub fn pathbar_sample(&self, now: u64) -> u64 {
        if self.settings.animations == files_view::theme::Animations::On {
            now
        } else {
            u64::MAX
        }
    }

    #[inline]
    pub fn sidebar_pointer_tint(&self, sample: u64) -> impl Fn(Rect) -> f32 + use<D> {
        let tint = self.input.header_feedback.tint;
        move |area| tint.amount(crate::input::FeedbackAction::Sidebar(area), sample)
    }

    #[inline]
    pub fn view_pointer_tints(&self, now: u64) -> [f32; 2] {
        let sample = self.pathbar_sample(now);
        std::array::from_fn(|index| {
            self.input
                .header_feedback
                .tint
                .amount(crate::input::FeedbackAction::View(index), sample)
        })
    }

    #[inline]
    pub fn hovered_pointer_row(&self) -> Option<usize> {
        match self.input.header_feedback.tint.hovered() {
            Some(crate::input::FeedbackAction::Row(index)) => Some(index),
            _ => None,
        }
    }

    #[inline]
    pub fn dialog_pointer_tints(
        &self,
        now: u64,
    ) -> (
        impl Fn(files_dialogs::Target) -> f32 + use<D>,
        impl Fn(files_dialogs::flash::TargetHit) -> f32 + use<D>,
    ) {
        let feedback = self.input.header_feedback.tint;
        let sample = self.pathbar_sample(now);
        (
            move |key| feedback.amount(crate::input::FeedbackAction::Operation(key), sample),
            move |key| feedback.amount(crate::input::FeedbackAction::Flash(key), sample),
        )
    }

    #[inline]
    pub fn picker_pointer_tint(&self, now: u64) -> impl Fn(files_picker::Target) -> f32 + use<D> {
        let tint = self.input.header_feedback.tint;
        let sample = self.pathbar_sample(now);
        move |key| tint.amount(crate::input::FeedbackAction::Picker(key), sample)
    }

    #[inline]
    pub fn header_paint_state(&mut self, now: u64) -> HeaderAmounts {
        let enabled = files_dialogs::layout::HeaderButton::ALL
            .map(|button| self.header_button_enabled(button));
        let (tints, enabled) =
            self.input
                .header_feedback
                .tints(now, self.settings.animations, enabled);
        HeaderAmounts {
            tints,
            enabled,
            view_tints: self.view_pointer_tints(now),
        }
    }

    #[inline]
    pub fn picker_enabled(&self) -> bool {
        self.picker.as_ref().is_some_and(|picker| {
            if let Some(save) = &picker.save {
                return save.filename().is_some();
            }

            if matches!(
                picker.mode(),
                stilra_desktop_picker::file_picker::Mode::Directory(_)
            ) {
                return true;
            }
            picker.has_selection(&self.list.entries, &self.filter, self.settings.hidden)
        })
    }

    #[inline]
    pub fn viewer_open(&self) -> bool {
        self.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.view.is_some())
    }

    #[inline]
    pub fn clear_file_press(&mut self) {
        if let Some(clipboard) = &mut self.wayland_clipboard {
            clipboard.press = None;
        }
    }

    #[inline]
    pub fn row_generation(&self) -> u64 {
        self.search.token.unwrap_or(self.navigation.generation)
    }
}
