use stilra_app::{
    ui::{Brush, Rect, Widgets},
    wl::Error,
};

use stilra_sys::time::monotonic_ns;

use files_dialogs::PaintedListing;

use files_app_state::{App, Host, input::paint_header, viewer, window::FirstFrame};
use files_view::{
    list::{self, RowMarks},
    paint::{PaintOutcome, StatusLine, paint_status},
    theme::Animations,
    viewport,
};

pub mod idle;
mod overlays;
mod schedule;

pub use files_view::paint::{DEVICE_FOOTER_TEXT, ScrollPaint};
use overlays::{Glass, paint_glass, paint_modals};
use schedule::PaintScheduleImpl;

pub trait PaintImpl {
    fn paint(&mut self) -> Result<Option<usize>, Error>;
}

trait Local {
    fn paint_ready(&mut self, start: u64) -> Result<PaintOutcome, Error>;
    fn sidebar_paint_state(&self) -> files_sidebar::PaintState;
    fn pathbar_sample_mut(&mut self, now: u64) -> u64;
    fn retained_rows_available(&self) -> bool;
    fn painted(&mut self, start: u64, count: usize);
}

impl<D: Host> PaintImpl for App<D> {
    fn paint(&mut self) -> Result<Option<usize>, Error> {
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
}

impl<D: Host> Local for App<D> {
    fn paint_ready(&mut self, start: u64) -> Result<PaintOutcome, Error> {
        let header = self.header_paint_state(start);
        let (pointer_sample, picker_tint) = (
            self.pathbar_sample_mut(start),
            self.picker_pointer_tint(start),
        );
        let sidebar_tint = self.sidebar_pointer_tint(pointer_sample);
        let sidebar_state = self.sidebar_paint_state();
        let (operation_tint, flash_tint) = self.dialog_pointer_tints(start);
        let dates = list::Dates::new(self.update_list_date(), &self.zone);
        let theme = &self.settings.look.theme;
        let current = self.navigation.history.path();
        let query = self.filter.query.as_ref();
        let (layout, grid) = (self.layout, self.settings.grid);
        let (drop_highlight, marquee) = (self.drop_highlight(), self.marquee_rect());
        let body_drop = drop_highlight.filter(|area| !layout.path.contains(area.x, area.y));
        let (picker_enabled, cursor) = (self.picker_enabled(), self.list_focus());
        let marks = RowMarks::new(current, self.ops.cut_paths(), self.sidebar.local_shares());
        let (item_animation, renaming) = self.list.item_state(start, self.renaming());
        let state = ViewState {
            translucent: self.settings.translucent,
            cursor,
            can_settle: self.retained_rows_available() && drop_highlight.or(marquee).is_none(),
            item_animation,
            renaming,
            search_active: self.search.active(),
        };
        let view = make_viewport_view(&self.list, marks, layout, theme, dates, state);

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
        let modals = (ops, flash, self.picker.as_ref(), &network.ui);
        let glass = Glass {
            layout,
            text: &mut *text,
            theme,
            damage: &mut self.damage,
        };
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
                    paint_header(brush, layout, header, view_toggle, start);
                    let path = (layout.path, query, self.input.keyboard_active);
                    pathbar.paint(brush, path, (pointer_sample, drop_highlight));
                }

                sidebar.paint(brush, layout.sidebar, current, sidebar_state, &sidebar_tint);

                if !grid.active {
                    let cols = (self.settings.sort, self.input.divider_active);
                    list.paint_columns(brush, layout, cols);
                }

                if !viewport {
                    view.paint_content(brush, grid, &self.thumbnails, row_labels);
                }

                if let Some(picker) = &mut self.picker {
                    let header_edit = pathbar.edit.is_some() || query.is_some();
                    picker.paint(brush, layout, picker_enabled, header_edit, &picker_tint);
                    picker.paint_status(brush, layout.footer, row_labels.0);
                } else if layout.footer.intersects(clip) && !self.sidebar.browsing {
                    let local_filter = query.is_some() && !self.search.active();
                    let line = StatusLine {
                        status: row_labels.0,
                        filtering: local_filter,
                        grid: grid.active,
                    };
                    paint_status(brush, layout, &list.entries, sidebar, current, line);
                }
                paint_list_feedback(brush, body_drop, marquee);
                let listing = PaintedListing {
                    scroll: list.scroll,
                    entries: &list.entries,
                };
                ops.paint(brush, layout, listing, separate_dialog, &operation_tint);
                let modals = (ops, flash, self.picker.as_ref(), &network.ui);
                paint_modals(brush, (layout, overlay_layer), modals, tints);
                viewer::paint(self.viewer.as_ref(), brush, layout.full);
            },
        )?;

        Ok(PaintOutcome {
            slots: result.map(|slots| if viewport { slots.max(2) } else { slots }),
            viewport,
            copy_scroll,
        })
    }

    fn sidebar_paint_state(&self) -> files_sidebar::PaintState {
        files_sidebar::PaintState {
            focused_cursor: (self.input.keyboard_navigation() && self.input.sidebar_focused)
                .then_some(self.input.sidebar_cursor),
            sidebar_action: self.input.sidebar_action,
            browsing_network: self.network.open(),
            network_active: self.network.active_action(),
        }
    }

    fn pathbar_sample_mut(&mut self, now: u64) -> u64 {
        let animated = self.settings.animations == Animations::On;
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

fn paint_list_feedback(brush: &mut Brush, drop: Option<Rect>, marquee: Option<Rect>) {
    if let Some(area) = drop {
        stilra_app::ui::widgets::drop_highlight(brush, area);
    }

    if let Some(area) = marquee {
        stilra_app::ui::widgets::selection_marquee(brush, area);
    }
}

struct ViewState {
    translucent: bool,
    cursor: Option<usize>,
    can_settle: bool,
    item_animation: Option<u64>,
    renaming: Option<usize>,
    search_active: bool,
}

fn make_viewport_view<'a>(
    list: &'a list::List,
    marks: RowMarks<'a>,
    layout: files_dialogs::layout::Layout,
    theme: &'a stilra_app::ui::Theme,
    dates: list::Dates<'a>,
    state: ViewState,
) -> viewport::View<'a> {
    let cut = marks.has_cut(state.search_active);
    let settled = state.can_settle && state.item_animation.is_none() && !cut;
    viewport::View {
        list,
        marks,
        layout,
        theme,
        background: Brush::solid_window_color(theme, state.translucent),
        dates,
        cursor: state.cursor,
        settled,
        item_animation: state.item_animation,
        renaming: state.renaming,
        cut,
    }
}
