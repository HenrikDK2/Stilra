//! Frame-readiness and damage-scheduling checks for the main window.

use files_app_state::{App, Host, window::FirstFrame};
use files_dialogs::Layer;
use files_view::{paint::ScrollPaint, theme::Animations};
use stilra_app::ui::Rect;
use stilra_sys::time::monotonic_ns;

use crate::{
    grid::expand::GridExpandImpl, navigation::folder_sizes::FolderSizesImpl, sidebar::SidebarImpl,
};

pub(super) trait PaintScheduleImpl {
    fn can_paint(&mut self) -> bool;
    fn overlay_damage(&self) -> Rect;
}

impl<D: Host> PaintScheduleImpl for App<D> {
    fn can_paint(&mut self) -> bool {
        if self.window.first_frame == FirstFrame::Unconfigured
            || !self.started
            || !self.window.target.can_repaint(self.view_size)
        {
            return false;
        }

        let now = monotonic_ns();
        self.advance_sidebar(now);
        self.scroll_tick(now);
        self.advance_viewer(now);

        if self
            .network
            .advance(now, self.settings.animations == Animations::On)
        {
            self.damage.add(self.overlay_damage());
        }
        if !self.damage.is_empty() {
            self.place_dialog();
        }
        if self.network.open() && !self.damage.is_empty() {
            self.refresh_network_cursor(now);
        }

        if self.view_toggle.needs_frame() {
            self.damage.add(self.layout.view_toggle());
        }

        if self.input.header_feedback.needs_frame {
            self.damage.add(self.layout.header);
        }

        if self.input.header_feedback.overlay_needs_frame || self.ops.overlay_easing(now) {
            self.damage.add(self.overlay_damage());
        }

        if self.input.header_feedback.sidebar_needs_frame {
            self.damage.add(self.layout.sidebar);
        }

        if self.pathbar.needs_frame {
            self.damage.add(self.layout.path);
        }

        self.settle_expansion(now);
        self.damage_size_fades(now);

        if let Some((index, id, click)) = self.list.click
            && click.released()
        {
            let view = self.layout.list;
            let area = view.cell(index, self.list.scroll).intersection(view.area());

            if self.list.entries.visible().get(index) == Some(&id) && !area.is_empty() {
                self.damage.add(area);

                if click.finished(now) {
                    self.list.click = None;
                }
            } else {
                self.list.click = None;
            }
        }

        !self.damage.is_empty()
            || matches!(self.scroll_paint, ScrollPaint::Copy { pending: true, .. })
    }

    /// Main-surface damage for an eased modal frame. Cards on the glass layer repaint
    /// there, and the glass layer is a synchronized child: the main surface only has to
    /// commit to present it, so one pixel of unchanged scrim stands in for a full repaint.
    /// The picker's footer and the folder chooser buttons sit on the main surface.
    fn overlay_damage(&self) -> Rect {
        let full = self.layout.full;

        if self.window.overlay_layer == Layer::Scrim
            && self.picker.is_none()
            && !self.ops.picking_folder()
        {
            Rect::new(full.x, full.y, 1, 1)
        } else {
            full
        }
    }
}
