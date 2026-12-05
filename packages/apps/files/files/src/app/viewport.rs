use stilra_app::{
    CroppedSurface,
    ui::{Brush, Damage, Painter, Rect, Rgba, Shapes, Text, Theme, ViewportGrid},
    wl::{Error, Scale},
};

use stilra_time::TimeZone;

use super::{
    layout::{Layout, ROW},
    list::List,
    window::Window,
};

const OVERSCAN: i32 = 4 * ROW;

pub(super) struct ListViewport {
    rows: CroppedSurface,
    highlight: CroppedSurface,
    cache: Option<(Rect, i32)>,
    hovered: Option<(Rect, usize, i32)>,
}

pub(super) struct View<'a> {
    pub layout: Layout,
    pub list: &'a List,
    pub theme: &'a Theme,
    pub background: Rgba,
    pub zone: &'a TimeZone,
    pub settled: bool,
}

impl Window {
    pub fn paint_list_viewport(
        &mut self,
        view: View<'_>,
        text: &mut Text,
        damage: &mut Damage,
    ) -> Result<bool, Error> {
        let Some(viewport) = &mut self.viewport else {
            return Ok(false);
        };

        viewport.paint(
            view,
            (&self.shell.shm, &self.shell.queue),
            (text, &mut self.shapes),
            damage,
            self.target.scale(),
        )
    }
}

impl ListViewport {
    pub fn new(rows: CroppedSurface, highlight: CroppedSurface) -> Self {
        Self {
            rows,
            highlight,
            cache: None,
            hovered: None,
        }
    }

    pub fn invalidate(&mut self) {
        self.cache = None;
    }

    pub fn active(&self) -> bool {
        self.cache.is_some()
    }

    pub fn trim(&mut self) {
        self.rows.trim();
        self.highlight.trim();
    }

    fn hide(&mut self, dirty: &mut Damage, shown: Rect) {
        self.cache = None;

        if self.rows.hide() {
            dirty.add(shown);
        }

        self.highlight.hide();
        self.hovered = None;
    }

    pub fn paint(
        &mut self,
        view: View<'_>,
        backing: (
            &stilra_app::wl::wayland_client::protocol::wl_shm::WlShm,
            &stilra_app::wl::wayland_client::QueueHandle<super::App>,
        ),
        drawing: (&mut Text, &mut Shapes),
        dirty: &mut Damage,
        scale: Scale,
    ) -> Result<bool, Error> {
        let View {
            layout,
            list,
            theme,
            background,
            zone,
            settled,
        } = view;
        let shown = layout.list.area();
        let max_scroll = layout.list.max_scroll(list.entries.visible().len());

        if !settled || scale != Scale::ONE || background.alpha != 255 || max_scroll == 0 {
            self.hide(dirty, shown);
            return Ok(false);
        }

        let changed = dirty.rects().iter().any(|area| area.intersects(shown));
        let top = self
            .cache
            .filter(|&(bounds, top)| {
                !changed && bounds == shown && (top..=top + 2 * OVERSCAN).contains(&list.scroll)
            })
            .map_or((list.scroll - OVERSCAN).max(0), |(_, top)| top);
        let (text, shapes) = drawing;
        let mut draw = |pixels: &mut [u32], clip, layout, position| {
            pixels.fill(0);
            let mut painter = Painter::in_region(pixels, clip, scale, shapes);
            painter.fill(clip, 0, background);
            let mut brush = Brush::new(&mut painter, text, theme);
            list.paint_at(&mut brush, layout, ("", None), (zone, None), position);
        };

        if changed || self.cache != Some((shown, top)) {
            let source = Rect {
                height: shown.height + 2 * OVERSCAN,
                ..shown
            };

            let wide = Layout {
                list: ViewportGrid::in_rect(source).row_height(ROW),
                ..layout
            };

            if !self.rows.draw(backing, source, |pixels, clip| {
                draw(pixels, clip, wide, (top, None));
            })? {
                self.hide(dirty, shown);
                return Ok(false);
            }
            self.cache = Some((shown, top));
        }

        let source = Rect::new(0, list.scroll - top, shown.width, shown.height);
        self.rows.crop((shown.x, shown.y), source);
        let hover = list
            .hovered
            .map(|index| {
                let area = layout.list.cell(index, list.scroll).intersection(shown);
                (area, index, list.scroll)
            })
            .filter(|(area, _, _)| !area.is_empty());
        if changed || hover != self.hovered {
            if let Some((area, index, scroll)) = hover {
                if self.highlight.draw(backing, area, |pixels, clip| {
                    draw(pixels, clip, layout, (scroll, Some(index)));
                })? {
                    self.highlight
                        .crop((area.x, area.y), Rect::new(0, 0, area.width, area.height));
                } else {
                    self.hide(dirty, shown);
                    return Ok(false);
                }
            } else {
                self.highlight.hide();
            }

            self.hovered = hover;
        }

        Ok(true)
    }
}
