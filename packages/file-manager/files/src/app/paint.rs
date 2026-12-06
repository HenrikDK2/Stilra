use std::borrow::Cow;

use stilra_app::{
    ui::{Brush, IconKind, Rect, Rgba, Widgets, text::Style},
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
}

impl App {
    pub fn paint(&mut self) -> Result<Option<usize>, Error> {
        if !self.can_paint() {
            return Ok(None);
        }

        let start = monotonic_ns();
        let layout = self.layout;
        let theme = &self.settings.look.theme;
        let current = self.navigation.history.path();
        let available = self.navigation_buttons();
        let count = self.list.entries.visible().len();
        let query = self.filter.query.as_ref();
        let grid = self.settings.grid;
        let thumbs = &self.thumbnails;

        let background = background(theme, self.settings.translucent);
        let drop_highlight = self.drop_highlight();
        let window = &mut self.window;
        let (list, sidebar, pathbar, text) =
            (&self.list, &self.sidebar, &self.pathbar, &mut self.text);
        let zone = &self.zone;
        let cut = self.ops.cut_names(current);
        let row_labels = (self.status.as_str(), query.map(|edit| edit.value()));
        let view = super::viewport::View {
            layout,
            list,
            theme,
            background,
            zone,
            settled: !grid.active
                && !thumbs.tiles.has_tiles()
                && self.navigation.metadata.is_none()
                && !self.navigation.inflight_metadata
                && !self.ops.overlays_list()
                && !self.flash.open()
                && cut.is_none()
                && drop_highlight.is_none(),
        };

        let viewport = window.paint_list_viewport(view, text, &mut self.damage)?;

        if viewport && self.damage.is_empty() {
            self.damage.add(Rect::new(0, 0, 1, 1));
        } else if !viewport
            && drop_highlight.is_none()
            && matches!(self.scroll_paint, ScrollPaint::Copy { .. })
        {
            let highlight = list
                .hovered
                .map(|index| layout.list.cell(index, list.scroll));
            window
                .target
                .scroll_region(layout.list.area(), list.scroll, highlight);
        }

        let result = window.target.paint_widgets(
            (window.role.surface(), self.view_size),
            (&window.shell.shm, &window.shell.queue),
            &mut self.damage,
            Widgets::new(text, theme, &mut window.shapes),
            |brush| {
                let clip = brush.painter.clip();
                brush.painter.fill(layout.full, 0, background);

                if layout.header.intersects(clip) {
                    header(brush, layout, available);
                    grid.paint_switch(brush, layout);
                    pathbar.paint(brush, layout.path, query, self.input.keyboard_active);
                }

                sidebar.paint(brush, layout.sidebar, current, &self.input);

                if !grid.active {
                    list.paint_columns(brush, layout, self.settings.sort);
                }

                if !viewport {
                    if grid.active && count != 0 {
                        grid.paint(brush, layout, list, thumbs);
                    } else {
                        list.paint_rows(brush, layout, row_labels, zone, &thumbs.tiles);
                    }

                    if let Some(names) = cut {
                        list.paint_cut(brush, layout, names, background);
                    }
                }

                if layout.footer.intersects(clip) {
                    let (footer, gauge) = footer_labels(
                        &list.entries,
                        sidebar,
                        current,
                        row_labels.0,
                        query.is_some(),
                        grid.active,
                    );
                    paint_footer(brush, layout, &footer, gauge.as_ref());
                }

                if let Some(area) = drop_highlight {
                    stilra_app::ui::widgets::drop_highlight(brush, area);
                }

                self.ops.paint(brush, layout, list.scroll);
                self.flash.paint(brush, layout);
            },
        )?;

        if result.is_some() {
            self.painted(start, count);
        }

        Ok(result.map(|slots| if viewport { slots.max(2) } else { slots }))
    }

    fn can_paint(&self) -> bool {
        use super::window::FirstFrame;

        self.window.first_frame != FirstFrame::Unconfigured
            && self.started
            && self.window.target.ready()
            && (!self.damage.is_empty()
                || matches!(self.scroll_paint, ScrollPaint::Copy { pending: true }))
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

fn background(theme: &stilra_app::ui::Theme, translucent: bool) -> Rgba {
    if translucent {
        theme.glass
    } else {
        Rgba {
            alpha: 255,
            ..theme.popover
        }
    }
}

fn footer_labels<'a>(
    listing: &'a files_core::Entries,
    sidebar: &Sidebar,
    current: &std::path::Path,
    status: &'a str,
    filtering: bool,
    grid: bool,
) -> (Cow<'a, str>, Option<(String, stilra_sys::fs::Space)>) {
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

    (text, device)
}

fn header(brush: &mut Brush, layout: Layout, available: [bool; 3]) {
    let icons = [
        IconKind::ChevronLeft,
        IconKind::ChevronRight,
        IconKind::ChevronUp,
        IconKind::Search,
        IconKind::List,
        IconKind::Minus,
        IconKind::Close,
    ];

    for (index, icon) in icons.into_iter().enumerate() {
        let area = layout.header_button(index);

        let color = if available.get(index).copied().unwrap_or(true) {
            brush.theme.text1
        } else {
            brush.theme.text3
        };
        brush.painter.fill(area, 7, brush.theme.card);
        brush.painter.glyph(0, icon, area, 18, color);
    }

    let area = layout.header;
    brush.painter.line(
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
        brush.theme.separator,
    );
}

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
        brush.label_left(label, Style::new(11, 450), info, brush.theme.text3);
    }
}
