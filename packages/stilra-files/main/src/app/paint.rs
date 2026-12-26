use stilra_app::{
    ui::{Brush, Rect, Widgets},
    wl::Error,
};

use stilra_sys::time::monotonic_ns;

use super::{App, input::paint_header, list::RowMarks, ops_ui::Layer};

mod footer;
mod idle;
mod overlays;
mod scroll;

pub(super) use footer::DEVICE_FOOTER_TEXT;
use footer::paint_status;
use overlays::{paint_glass, paint_modals};
pub(super) use scroll::ScrollPaint;

impl App {
    pub fn paint(&mut self) -> Result<Option<usize>, Error> {
        if !self.can_paint() {
            return Ok(None);
        }

        let start = monotonic_ns();
        let outcome = self.paint_ready(start)?;
        if outcome.slots.is_some() {
            let updated = (!outcome.viewport).then_some(outcome.copy_scroll).flatten();
            self.scroll_paint.record_painted(updated);
            self.painted(start, self.list.entries.visible().len());
        } else {
            let current = (self.layout.list.area(), self.list.scroll);
            self.scroll_paint
                .clear_if_noop(self.damage.is_empty(), outcome.viewport, current);
        }
        Ok(outcome.slots)
    }

    fn paint_ready(&mut self, start: u64) -> Result<scroll::PaintOutcome, Error> {
        let (header, view_tints) = (
            self.header_paint_state(start),
            self.view_pointer_tints(start),
        );
        let (pointer_sample, picker_tint) =
            (self.pathbar_sample(start), self.picker_pointer_tint(start));
        let sidebar_tint = self.sidebar_pointer_tint(pointer_sample);
        let (operation_tint, flash_tint) = self.dialog_pointer_tints(start);
        let dates = super::list::Dates::new(self.update_list_date(), &self.zone);
        let theme = &self.settings.look.theme;
        let current = self.navigation.history.path();
        let query = self.filter.query.as_ref();
        let (layout, grid) = (self.layout, self.settings.grid);
        let (drop_highlight, marquee) = (self.drop_highlight(), self.marquee_rect());
        let body_drop = drop_highlight.filter(|area| !layout.path.contains(area.x, area.y));
        let (picker_enabled, cursor) = (self.picker_enabled(), self.list_focus());
        let (item_animation, renaming) = self.list.item_state(start, self.renaming());
        let marks = RowMarks::new(current, self.ops.cut_paths(), self.sidebar.local_shares());
        let cut = marks.has_cut(self.search.active());
        let settled = self.retained_rows_available()
            && item_animation.is_none()
            && !cut
            && drop_highlight.or(marquee).is_none();
        let view = build_view(
            (&self.list, marks),
            (layout, theme, self.settings.translucent),
            (dates, cursor, settled),
        );

        let (view_toggle, window) = (&mut self.view_toggle, &mut self.window);
        let (list, sidebar, pathbar, text) =
            (&self.list, &self.sidebar, &self.pathbar, &mut self.text);
        let status = self.search.status_for(&self.status);
        let row_labels = (status, query.map(|edit| edit.value()));
        let copying = self.scroll_paint.copying(drop_highlight.or(marquee));
        let viewport = window.prepare_list_paint(view, text, &mut self.damage, copying)?;
        let copy_scroll = copying.then_some((layout.list.area(), list.scroll));

        let (ops, flash, network) = (&self.ops, &self.flash, &self.network);
        let tints = (&operation_tint, &flash_tint, &picker_tint);
        let modals = (ops, flash, self.picker.as_ref(), network);
        let glass = (layout, &mut *text, theme, &mut self.damage);
        let (separate_dialog, overlay_layer) = paint_glass(window, glass, modals, tints)?;

        let result = window.target.paint_window_widgets(
            (window.role.surface(), self.view_size),
            (&window.shell.shm, &window.shell.queue),
            (
                &mut self.damage,
                Widgets::new(text, theme, &mut window.shapes),
                self.settings.translucent,
            ),
            (&window.frost, &mut window.frost_region),
            |brush| {
                let clip = brush.painter.clip();

                if layout.header.intersects(clip) {
                    paint_header(brush, layout, header, view_tints, view_toggle, start);
                    let path = (layout.path, query, self.input.keyboard_active);
                    pathbar.paint(brush, path, (pointer_sample, drop_highlight));
                }

                sidebar.paint(
                    brush,
                    layout.sidebar,
                    current,
                    (&self.input, network),
                    &sidebar_tint,
                );

                if !grid.active {
                    list.paint_columns(brush, layout, (self.settings.sort, &self.input));
                }

                if !viewport {
                    view.paint_content(
                        brush,
                        (grid, &self.thumbnails),
                        row_labels,
                        (item_animation, renaming),
                        cut,
                    );
                }

                if let Some(picker) = &mut self.picker {
                    let header_edit = pathbar.edit.is_some() || query.is_some();
                    picker.paint(brush, layout, picker_enabled, header_edit, &picker_tint);
                    picker.paint_status(brush, layout.footer, row_labels.0);
                } else if layout.footer.intersects(clip) && !self.sidebar.browsing {
                    let local_filter = query.is_some() && !self.search.active();
                    let state = (row_labels.0, local_filter, grid.active);
                    paint_status(brush, layout, &list.entries, sidebar, current, state);
                }

                paint_list_feedback(brush, body_drop, marquee);
                let ops_list = (list.scroll, &list.entries);
                ops.paint(brush, layout, ops_list, separate_dialog, &operation_tint);
                let modals = (ops, flash, self.picker.as_ref(), network);
                paint_modals(brush, (layout, overlay_layer), modals, tints);
                super::viewer::paint(self.viewer.as_ref(), brush, layout.full);
            },
        )?;

        Ok(scroll::PaintOutcome {
            slots: result.map(|slots| if viewport { slots.max(2) } else { slots }),
            viewport,
            copy_scroll,
        })
    }

    pub(super) fn list_focus(&self) -> Option<usize> {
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

    fn can_paint(&mut self) -> bool {
        use super::window::FirstFrame;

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

        if self.network.advance(
            now,
            self.settings.animations == super::theme::Animations::On,
        ) {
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

    fn pathbar_sample(&mut self, now: u64) -> u64 {
        let animated = self.settings.animations == super::theme::Animations::On;
        self.pathbar.needs_frame = animated && self.pathbar.moving(now);

        if animated { now } else { u64::MAX }
    }

    fn retained_rows_available(&self) -> bool {
        let theme = &self.settings.look.theme;
        let glass = self.settings.translucent
            && theme.frost
            && theme.window_glass().alpha < 255
            && self.window.frost.supported();

        !self.settings.grid.active
            && !glass
            && !self.thumbnails.has_previews()
            && self.navigation.metadata.is_none()
            && !self.navigation.inflight_metadata
            && self.list.size_fades.is_empty()
            && !self.ops.overlays_list()
            && !self.flash.open()
            && !self.network.open()
            && !self.viewer_open()
    }

    fn painted(&mut self, start: u64, count: usize) {
        use super::window::FirstFrame;

        let now = monotonic_ns();
        self.window.first_frame = self.window.first_frame.max(FirstFrame::Submitted);
        self.window.awaiting_frame = true;

        if self.pending_changes != 0 {
            let count = std::mem::take(&mut self.pending_changes);
            self.trace.emit(format_args!("files-update n={count}"));
        }

        if let Some(listing) = self.pending_list_trace.take() {
            self.trace.emit(format_args!(
                "files-listed n={count} ns={} path={:?}",
                now - listing,
                self.current(),
            ));
        }

        self.trace.emit(format_args!(
            "files-frame n={count} scroll={} size={}x{} ns={}",
            self.list.scroll,
            self.view_size.width,
            self.view_size.height,
            now - start
        ));
    }
}

fn build_view<'a>(
    (list, marks): (&'a super::list::List, RowMarks<'a>),
    (layout, theme, translucent): (super::layout::Layout, &'a stilra_app::ui::Theme, bool),
    (dates, cursor, settled): (super::list::Dates<'a>, Option<usize>, bool),
) -> super::viewport::View<'a> {
    super::viewport::View {
        marks,
        layout,
        list,
        theme,
        background: Brush::solid_window_color(theme, translucent),
        dates,
        cursor,
        settled,
    }
}

fn paint_list_feedback(brush: &mut Brush, drop: Option<Rect>, marquee: Option<Rect>) {
    if let Some(area) = drop {
        stilra_app::ui::widgets::drop_highlight(brush, area);
    }

    if let Some(area) = marquee {
        stilra_app::ui::widgets::selection_marquee(brush, area);
    }
}
