use std::sync::Arc;

#[path = "scroll_feed.rs"]
mod feed;
pub use feed::ScrollFeed;

#[path = "scroll_driver.rs"]
mod driver;
pub use driver::{FRAME_NS as SCROLL_FRAME_NS, ScrollDriver};

use crate::{
    CroppedSurface,
    ui::{Damage, Rect, ViewportGrid},
    wl::{
        BufferData, Error, Scale,
        wayland_client::{
            Dispatch, QueueHandle,
            protocol::{wl_buffer::WlBuffer, wl_shm::WlShm, wl_shm_pool::WlShmPool},
        },
    },
};

/// Retains opaque list rows and their hover highlight on synchronized children.
///
/// ```no_run
/// # use stilra_app::{CroppedSurface, ScrollViewport};
/// # fn make(rows: CroppedSurface, highlight: CroppedSurface) {
/// let mut viewport = ScrollViewport::new(rows, highlight);
/// viewport.invalidate();
/// # }
/// ```
pub struct ScrollViewport {
    rows: CroppedSurface,
    highlight: CroppedSurface,
    cache: Option<(Rect, i32)>,
    hovered: Option<(Rect, usize, i32)>,
}

/// Current layout and interaction for retained, single-column scrolling.
///
/// ```
/// use stilra_app::{ScrollView, ui::{Rect, ViewportGrid}};
/// let geometry = ViewportGrid::in_rect(Rect::new(0, 0, 400, 300)).row_height(32);
/// let view = ScrollView { geometry, count: 100, scroll: 32, hovered: None, settled: true };
/// ```
pub struct ScrollView {
    pub geometry: ViewportGrid,
    pub count: usize,
    pub scroll: i32,
    pub hovered: Option<usize>,
    /// Enable retention only after the caller can paint opaque, stable rows.
    pub settled: bool,
}

impl ScrollViewport {
    pub fn new(rows: CroppedSurface, highlight: CroppedSurface) -> Self {
        Self {
            rows,
            highlight,
            cache: None,
            hovered: None,
        }
    }

    /// Allow the compositor to skip covered content. Both children must
    /// paint a fully opaque background, including empty and overscan rows.
    pub fn new_opaque(rows: CroppedSurface, highlight: CroppedSurface) -> Self {
        Self::new(rows.for_opaque_rows(), highlight.for_opaque_rows())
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

    pub fn paint<D>(
        &mut self,
        view: ScrollView,
        backing: (&WlShm, &QueueHandle<D>),
        dirty: &mut Damage,
        scale: Scale,
        mut draw: impl FnMut(&mut [u32], Rect, ViewportGrid, (i32, Option<usize>)),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlBuffer, Arc<BufferData>> + Dispatch<WlShmPool, ()> + 'static,
    {
        let ScrollView {
            geometry,
            count,
            scroll,
            hovered,
            settled,
        } = view;
        let shown = geometry.area();
        let row_height = geometry.cell_height();
        let overscan = 4 * row_height;
        let max_scroll = geometry.max_scroll(count);

        if !settled || scale != Scale::ONE || max_scroll == 0 {
            self.hide(dirty, shown);
            return Ok(false);
        }

        let changed = dirty.rects().iter().any(|area| area.intersects(shown));
        let top = self
            .cache
            .filter(|&(bounds, top)| {
                !changed && bounds == shown && (top..=top + 2 * overscan).contains(&scroll)
            })
            .map_or((scroll - overscan).max(0), |(_, top)| top);
        if changed || self.cache != Some((shown, top)) {
            let source = Rect {
                height: shown.height + 2 * overscan,
                ..shown
            };

            let wide = ViewportGrid::in_rect(source).row_height(row_height);

            if !self
                .rows
                .draw_rows(backing, source, (row_height, top), |pixels, clip| {
                    draw(pixels, clip, wide, (top, None));
                })?
            {
                self.hide(dirty, shown);
                return Ok(false);
            }
            self.cache = Some((shown, top));
        }

        let source = Rect::new(0, scroll - top, shown.width, shown.height);
        self.rows.crop((shown.x, shown.y), source);
        let hover = hovered
            .map(|index| {
                let area = geometry.cell(index, scroll).intersection(shown);
                (area, index, scroll)
            })
            .filter(|(area, _, _)| !area.is_empty());
        if changed || hover != self.hovered {
            if let Some((area, index, scroll)) = hover {
                if self.highlight.draw(backing, area, |pixels, clip| {
                    draw(pixels, clip, geometry, (scroll, Some(index)));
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
