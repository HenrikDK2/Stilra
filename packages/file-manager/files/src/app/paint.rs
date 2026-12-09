use std::borrow::Cow;

use stilra_app::{
    ui::{Brush, Rect, Widgets, text::Style},
    wl::Error,
};

use stilra_sys::time::monotonic_ns;

use super::{
    App,
    input::paint_header,
    layout::Layout,
    list::bytes,
    sidebar::{Sidebar, gauge},
};

pub(super) enum ScrollPaint {
    Redraw,
    Copy { pending: bool },
}

impl ScrollPaint {
    pub fn from_env() -> Self {
        if std::env::var_os("WM_FILES_SCROLL").is_some_and(|mode| mode == "redraw") {
            Self::Redraw
        } else {
            Self::Copy { pending: false }
        }
    }

    fn copying(&self, drop: Option<Rect>) -> bool {
        drop.is_none() && matches!(self, Self::Copy { .. })
    }
}

impl App {
    pub fn paint(&mut self) -> Result<Option<usize>, Error> {
        if !self.can_paint() {
            return Ok(None);
        }

        let start = monotonic_ns();
        let header = self.header_paint_state(start);
        let view_tints = self.view_pointer_tints(start);

        let pointer_sample = self.pathbar_sample(start);
        let picker_tint = self.picker_pointer_tint(start);
        let sidebar_tint = self.sidebar_pointer_tint(pointer_sample);
        let (operation_tint, flash_tint) = self.dialog_pointer_tints(start);
        let dates = super::list::Dates::new(self.update_list_date(), &self.zone);
        let theme = &self.settings.look.theme;
        let current = self.navigation.history.path();
        let (layout, grid, thumbs) = (self.layout, self.settings.grid, &self.thumbnails);
        let count = self.list.entries.visible().len();
        let query = self.filter.query.as_ref();

        let background = Brush::solid_window_color(theme, self.settings.translucent);
        let drop_highlight = self.drop_highlight();
        let body_drop = drop_highlight.filter(|area| !layout.path.contains(area.x, area.y));
        let marquee = self.marquee_rect();
        let picker_enabled = self.picker_enabled();
        let retained_rows = self.retained_rows_available();
        let view_toggle = &mut self.view_toggle;
        let window = &mut self.window;
        let (list, sidebar, pathbar, text) =
            (&self.list, &self.sidebar, &self.pathbar, &mut self.text);
        let item_animation = list.click.map(|_| start);
        let cut = self.ops.cut_names(current);
        let row_labels = (self.status.as_str(), query.map(|edit| edit.value()));
        let view = super::viewport::View {
            layout,
            list,
            theme,
            background,
            dates,
            settled: retained_rows
                && item_animation.is_none()
                && cut.is_none()
                && marquee.is_none()
                && drop_highlight.is_none(),
        };

        let viewport = window.prepare_list_paint(
            view,
            text,
            &mut self.damage,
            self.scroll_paint.copying(drop_highlight.or(marquee)),
        )?;

        let separate_dialog =
            window.paint_confirmations(&self.ops, layout, text, theme, &operation_tint)?;

        let result = window.target.paint_frosted_widgets(
            (window.role.surface(), self.view_size),
            (&window.shell.shm, &window.shell.queue),
            (
                &mut self.damage,
                Widgets::new(text, theme, &mut window.shapes),
            ),
            (&window.frost, &mut window.frost_region),
            |brush| {
                let clip = brush.painter.clip();
                brush.window_background(layout.full, self.settings.translucent);

                if layout.header.intersects(clip) {
                    paint_header(brush, layout, header, view_tints, view_toggle, start);
                    let path = (layout.path, query, self.input.keyboard_active);
                    pathbar.paint(brush, path, (pointer_sample, drop_highlight));
                }

                sidebar.paint(brush, layout.sidebar, current, &self.input, &sidebar_tint);

                if !grid.active {
                    list.paint_columns(brush, layout, (self.settings.sort, &self.input));
                }

                if !viewport {
                    if grid.active && count != 0 {
                        grid.paint(brush, layout, list, thumbs, item_animation);
                    } else {
                        let tiles = (&thumbs.tiles, item_animation);
                        list.paint_rows(brush, layout, row_labels, dates, tiles);
                    }

                    if let Some(names) = cut {
                        list.paint_cut(brush, layout, names, background);
                    }
                }

                if let Some(picker) = &mut self.picker {
                    picker.paint(brush, layout, picker_enabled, &picker_tint);
                } else if layout.footer.intersects(clip) && !self.sidebar.browsing {
                    let state = (row_labels.0, query.is_some(), grid.active);
                    paint_status(brush, layout, &list.entries, sidebar, current, state);
                }

                paint_list_feedback(brush, body_drop, marquee);

                self.ops
                    .paint(brush, layout, list.scroll, separate_dialog, &operation_tint);
                self.flash.paint(brush, layout, &flash_tint);

                if let Some(picker) = &mut self.picker {
                    picker.paint_modal(brush, layout.full, &picker_tint);
                }

                super::viewer::paint(self.viewer.as_ref(), brush, layout.full);
            },
        )?;

        Ok(result.map(|slots| {
            self.painted(start, count);

            if viewport { slots.max(2) } else { slots }
        }))
    }

    fn can_paint(&mut self) -> bool {
        use super::window::FirstFrame;

        if self.window.first_frame == FirstFrame::Unconfigured
            || !self.started
            || !self.window.target.ready()
        {
            return false;
        }

        let now = monotonic_ns();
        self.advance_sidebar(now);
        self.scroll_tick(now);

        if self.view_toggle.needs_frame() {
            self.damage.add(self.layout.view_toggle());
        }

        if self.input.header_feedback.needs_frame {
            self.damage.add(self.layout.header);
        }

        if self.input.header_feedback.overlay_needs_frame || self.ops.compress_easing(now) {
            self.damage.add(self.layout.full);
        }

        if self.input.header_feedback.sidebar_needs_frame {
            self.damage.add(self.layout.sidebar);
        }

        if self.pathbar.needs_frame {
            self.damage.add(self.layout.path);
        }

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

        !self.damage.is_empty() || matches!(self.scroll_paint, ScrollPaint::Copy { pending: true })
    }

    fn pathbar_sample(&mut self, now: u64) -> u64 {
        let animated = self.settings.animations == super::theme::Animations::On;
        self.pathbar.needs_frame = animated && self.pathbar.moving(now);

        if animated { now } else { u64::MAX }
    }

    fn retained_rows_available(&self) -> bool {
        !self.settings.grid.active
            && !(self.settings.translucent && self.settings.look.theme.frost)
            && !self.thumbnails.tiles.has_tiles()
            && self.navigation.metadata.is_none()
            && !self.navigation.inflight_metadata
            && self.list.size_fades.is_empty()
            && !self.ops.overlays_list()
            && !self.flash.open()
            && !self.viewer_open()
    }

    fn painted(&mut self, start: u64, count: usize) {
        use super::window::FirstFrame;

        if let ScrollPaint::Copy { pending } = &mut self.scroll_paint {
            *pending = false;
        }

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

fn paint_status(
    brush: &mut Brush,
    layout: Layout,
    listing: &files_core::Entries,
    sidebar: &Sidebar,
    current: &std::path::Path,
    (status, filtering, grid): (&str, bool, bool),
) {
    let count = listing.visible().len();
    let selected = listing.selection().count();

    let name = (grid && selected == 1)
        .then(|| listing.selection().next())
        .flatten()
        .and_then(|id| listing.name(id));
    let text = if !status.is_empty() {
        Cow::Borrowed(status)
    } else if let Some(name) = name {
        name.to_string_lossy()
    } else if selected > 0 {
        Cow::Owned(format!("{count} items · {selected} selected"))
    } else if filtering {
        Cow::Owned(format!("{count} of {} items", listing.len()))
    } else {
        Cow::Owned(format!("{count} items"))
    };
    let device = sidebar.current_space(current).map(|(name, space)| {
        (
            format!(
                "{name} · {} free of {}",
                bytes(space.available),
                bytes(space.total)
            ),
            space,
        )
    });

    paint_footer(brush, layout, &text, device.as_ref());
}

pub(super) const DEVICE_FOOTER_TEXT: Style = Style::new(11, 450);
const DEVICE_LABEL_MAX: i32 = 216;
const GAUGE_WIDTH: i32 = 74;
const FOOTER_GAP: i32 = 12;

fn paint_footer(
    brush: &mut Brush,
    layout: Layout,
    status: &str,
    device: Option<&(String, stilra_sys::fs::Space)>,
) {
    let area = layout.footer;
    brush.painter.line(
        Rect::new(area.x, area.y, area.width, 1),
        brush.theme.separator,
    );
    // The device label ends 14 px from the right edge, mirroring the left
    // inset of the status text; the gauge keeps a fixed gap before it.
    let mut reserved = 14;

    if let Some((label, space)) = device {
        let width = brush
            .text
            .measure(label, DEVICE_FOOTER_TEXT)
            .min(DEVICE_LABEL_MAX);
        let info = Rect::new(area.right() - 14 - width, area.y, width, area.height);
        brush.label_right(label, DEVICE_FOOTER_TEXT, info, brush.theme.text3);
        let bar = Rect::new(
            info.x - FOOTER_GAP - GAUGE_WIDTH,
            area.y + 13,
            GAUGE_WIDTH,
            4,
        );
        gauge(brush, bar, Some(*space));
        reserved = area.right() - bar.x + FOOTER_GAP;
    }

    let status_width = (area.width - 14 - reserved).max(0);
    let status_area = Rect::new(area.x + 14, area.y, status_width, area.height);
    brush.label_left(status, Style::new(12, 450), status_area, brush.theme.text2);
}
