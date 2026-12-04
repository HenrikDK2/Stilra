//! Painting of the host's overlays into shm buffers.
use super::{
    host::Host,
    layout::Layout,
    paint::{self, View},
    ui::{brush::wash, dialog::scrim, painter::Painter, text::Text, theme::Look},
};

use shared_raster::Canvas;

/// Picker backdrop: 40% black.
const PICKER_SCRIM: u32 = 0x0000_0066;

impl Host {
    pub(super) fn paint_all(&mut self) {
        self.paint_picker();
        self.paint_region();
        self.paint_consent();
    }

    fn look(&mut self) -> Look {
        self.look.get_or_insert_with(Look::load).clone()
    }

    fn paint_picker(&mut self) {
        let look = self.look();
        let text = self
            .text
            .get_or_insert_with(|| Text::new(&look.font, &look.mono));
        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let Some(surface) = &mut active.surface else {
            return;
        };

        if !surface.mapped() || !link.state.feed.seen {
            return;
        }

        if surface.busy() {
            surface.stale = true;
            return;
        }

        let (width, height) = surface.size;

        self.pixels.clear();
        self.pixels.resize(width as usize * height as usize, 0);
        scrim(&mut self.pixels, PICKER_SCRIM);

        let catalog = &link.state.feed.catalog;
        let layout = Layout::new(width, height, &active.model, catalog);
        let view = View {
            model: &active.model,
            catalog,
            layout: &layout,
            images: &link.state.thumbs.images,
            hover: active.hover,
        };

        let mut painter = Painter {
            canvas: Canvas::new(
                &mut self.pixels,
                width as u32,
                height as u32,
                width as usize,
            ),
            brush: &mut self.brush,
            text,
            theme: &look.theme,
        };

        paint::paint(&mut painter, &view);

        if let Some(shm) = &link.state.globals.shm {
            surface.present(&self.pixels, shm, &link.queue.handle());
            let _ = link.connection.flush();
        }
    }

    fn paint_region(&mut self) {
        let look = self.look();
        let text = self
            .text
            .get_or_insert_with(|| Text::new(&look.font, &look.mono));
        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let (Some(region), Some(surface)) = (&active.region, &mut active.region_surface) else {
            return;
        };

        if !surface.mapped() {
            return;
        }

        if surface.busy() {
            surface.stale = true;
            return;
        }

        let (width, height) = surface.size;

        self.pixels.clear();
        self.pixels.resize(width as usize * height as usize, 0);
        region.paint_scrim(&mut self.pixels, look.region_scrim());

        let mut painter = Painter {
            canvas: Canvas::new(
                &mut self.pixels,
                width as u32,
                height as u32,
                width as usize,
            ),
            brush: &mut self.brush,
            text,
            theme: &look.theme,
        };

        region.paint(&mut painter);

        if let Some(shm) = &link.state.globals.shm {
            surface.present(&self.pixels, shm, &link.queue.handle());
            let _ = link.connection.flush();
        }
    }

    pub(super) fn paint_consent(&mut self) {
        let look = self.look();
        let text = self
            .text
            .get_or_insert_with(|| Text::new(&look.font, &look.mono));
        let (Some(link), Some(consent)) = (&mut self.link, &mut self.consent) else {
            return;
        };

        let surface = &mut consent.surface;

        if !surface.mapped() {
            return;
        }

        if surface.busy() {
            surface.stale = true;
            return;
        }

        let (width, height) = surface.size;

        self.pixels.clear();
        self.pixels.resize(width as usize * height as usize, 0);
        wash(&mut self.pixels, PICKER_SCRIM);

        let mut painter = Painter {
            canvas: Canvas::new(
                &mut self.pixels,
                width as u32,
                height as u32,
                width as usize,
            ),
            brush: &mut self.brush,
            text,
            theme: &look.theme,
        };

        consent.consent.paint(&mut painter, width, height);

        if let Some(shm) = &link.state.globals.shm {
            surface.present(&self.pixels, shm, &link.queue.handle());
            let _ = link.connection.flush();
        }
    }
}
