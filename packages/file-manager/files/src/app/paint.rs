use std::borrow::Cow;

use stilra_app::{
    ui::{
        Brush, IconKind, Rect, Widgets,
        interact::State,
        text::Style,
        widgets::{Button, Segmented},
    },
    wl::Error,
};

use stilra_sys::time::monotonic_ns;

use super::{
    App,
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

        let (start, available) = (monotonic_ns(), self.navigation_buttons());
        let dates = super::list::Dates::new(self.update_list_date(), &self.zone);
        let theme = &self.settings.look.theme;
        let current = self.navigation.history.path();
        let (layout, grid, thumbs) = (self.layout, self.settings.grid, &self.thumbnails);
        let (count, query) = (
            self.list.entries.visible().len(),
            self.filter.query.as_ref(),
        );

        let translucent = self.settings.translucent;
        let background = Brush::solid_window_color(theme, translucent);
        let drop_highlight = self.drop_highlight();
        let body_drop = drop_highlight.filter(|area| !layout.path.contains(area.x, area.y));
        let picker_enabled = self.picker_enabled();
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
            settled: !grid.active
                && !(translucent && theme.frost)
                && !thumbs.tiles.has_tiles()
                && self.navigation.metadata.is_none()
                && !self.navigation.inflight_metadata
                && !self.ops.overlays_list()
                && !self.flash.open()
                && item_animation.is_none()
                && cut.is_none()
                && drop_highlight.is_none(),
        };

        let viewport = window.prepare_list_paint(
            view,
            text,
            &mut self.damage,
            self.scroll_paint.copying(drop_highlight),
        )?;

        let separate_dialog = window.paint_confirmations(&self.ops, layout, text, theme)?;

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
                brush.window_background(layout.full, translucent);

                if layout.header.intersects(clip) {
                    header(brush, layout, available, view_toggle, start);
                    let path = (layout.path, query, self.input.keyboard_active);
                    pathbar.paint(brush, path, (start, drop_highlight));
                }

                sidebar.paint(brush, layout.sidebar, current, &self.input);

                if !grid.active {
                    list.paint_columns(brush, layout, self.settings.sort);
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
                    picker.paint(brush, layout, picker_enabled, self.input.at);
                } else if layout.footer.intersects(clip) {
                    let state = (row_labels.0, query.is_some(), grid.active);
                    paint_status(brush, layout, &list.entries, sidebar, current, state);
                }

                if let Some(area) = body_drop {
                    stilra_app::ui::widgets::drop_highlight(brush, area);
                }

                self.ops.paint(brush, layout, list.scroll, separate_dialog);
                self.flash.paint(brush, layout);

                if let Some(picker) = &mut self.picker {
                    picker.paint_modal(brush, layout.full);
                }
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

        if self.view_toggle.needs_frame() {
            self.damage.add(self.layout.view_toggle());
        }

        if let Some(area) = self.pathbar.advance() {
            self.damage.add(area);
        }

        if let Some((index, id, click)) = self.list.click
            && click.released()
        {
            let view = self.layout.list;
            let area = view.cell(index, self.list.scroll).intersection(view.area());

            if self.list.entries.visible().get(index) == Some(&id) && !area.is_empty() {
                self.damage.add(area);

                if click.finished(monotonic_ns()) {
                    self.list.click = None;
                }
            } else {
                self.list.click = None;
            }
        }

        !self.damage.is_empty() || matches!(self.scroll_paint, ScrollPaint::Copy { pending: true })
    }

    fn navigation_buttons(&self) -> [bool; 3] {
        let history = &self.navigation.history;

        [
            history.back().is_some(),
            history.forward().is_some(),
            history.path().parent().is_some(),
        ]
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

fn header(
    brush: &mut Brush,
    layout: Layout,
    available: [bool; 3],
    view_toggle: &mut Segmented<[IconKind; 2]>,
    now: u64,
) {
    let icons = [
        IconKind::ChevronLeft,
        IconKind::ChevronRight,
        IconKind::ChevronUp,
        IconKind::Search,
        IconKind::Minus,
        IconKind::Close,
    ];

    for (index, icon) in icons.into_iter().enumerate() {
        let area = layout.header_button(index);

        let state = State {
            disabled: !available.get(index).copied().unwrap_or(true),
            ..State::default()
        };

        Button::icon(area, icon, 0).radius(7).paint(brush, state);
    }

    let area = layout.header;
    brush.painter.line(
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
        brush.theme.separator,
    );

    let toggle = layout.view_toggle();

    if toggle.intersects(brush.painter.clip()) {
        view_toggle.paint(brush, toggle, now);
    }
}

pub(super) const DEVICE_FOOTER_TEXT: Style = Style::new(11, 450);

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
    let reserved = if device.is_some() { 324 } else { 14 };
    let status_area = Rect::new(area.x + 14, area.y, area.width - reserved - 14, area.height);
    brush.label_left(status, Style::new(12, 450), status_area, brush.theme.text2);

    if let Some((label, space)) = device {
        gauge(
            brush,
            Rect::new(area.right() - 310, area.y + 13, 74, 4),
            Some(*space),
        );
        let info = Rect::new(area.right() - 224, area.y, 216, area.height);
        brush.label_left(label, DEVICE_FOOTER_TEXT, info, brush.theme.text3);
    }
}
