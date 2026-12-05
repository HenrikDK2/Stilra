//! Painting of the host's overlays into shm buffers.
use super::{
    host::Host,
    layout::Layout,
    model::Purpose,
    paint::{self, View},
    session::State,
    surface::{Kind, Surface},
    ui::painter::Painter,
};

use stilra_app::PixelCanvas;
use stilra_ui::{Look, Rect, Rgba, Scale, Shapes, Text};
use wayland_client::{EventQueue, protocol::wl_shm::WlShm};

const DIM: Rgba = Rgba::new(0, 0, 0, 0x66);

fn dim(pixels: &mut [u32], _: Scale, _: &Look) {
    pixels.fill(DIM.premultiplied_argb());
}

impl Host {
    pub(super) fn paint_all(&mut self, redraw: bool) {
        let Some(link) = &self.link else {
            return;
        };

        let Some(shm) = &link.state.globals.shm else {
            return;
        };

        let mut paint = OverlayPaint {
            shm,
            queue: &link.queue,
            look: &mut self.look,
            text: &mut self.text,
            shapes: &mut self.shapes,
            canvas: &mut self.canvas,
            redraw,
            committed: false,
        };

        if let Some(active) = &mut self.active {
            if let Some(surface) = &mut active.surface
                && link.state.feed.seen
            {
                if redraw {
                    surface.invalidate();
                }

                if surface.pending() && surface.available() {
                    let catalog = &link.state.feed.catalog;
                    let size = surface.size();
                    let (width, height) = (size.width as i32, size.height as i32);
                    let layout = Layout::new(width, height, &active.model, catalog);
                    let surface_bounds = Rect::new(0, 0, width, height);
                    let dialog = layout.dialog.inset(-24);

                    // Other picker titles can contain arbitrarily long app labels.
                    let bounds = if active.model.context.purpose == Purpose::Screenshot {
                        dialog
                    } else {
                        Rect::new(0, dialog.y, width, dialog.height)
                    };
                    let bounds = bounds.intersection(surface_bounds);

                    let bounds = (width >= 1920 && height >= 1080).then_some(bounds);
                    paint.view(surface, bounds, dim, |painter, _, _| {
                        let view = View {
                            model: &active.model,
                            catalog,
                            layout: &layout,
                            images: &link.state.thumbs.images,
                            hover: active.hover,
                        };

                        paint::paint(painter, &view);
                    });
                }
            }

            if let (Some(region), Some(surface)) = (&active.region, &mut active.region_surface) {
                paint.view(
                    surface,
                    None,
                    |pixels, scale, look| {
                        let alpha = if look.light { 122 } else { 140 };

                        pixels.fill(0);
                        region.paint_scrim(pixels, scale, Rgba::new(0, 0, 0, alpha));
                    },
                    |painter, _, _| region.paint(painter),
                );
            }

            if let (Some(color), Some(surface)) = (&active.color, &mut active.color_surface) {
                // Capture needs the output behind the transparent color overlay.
                let committed = paint.view(
                    surface,
                    None,
                    |pixels, _, _| pixels.fill(0),
                    |painter, _, _| color.paint(painter),
                );

                if committed
                    && !active.color_reported
                    && let Some(output) = link.state.output_of(Kind::Color)
                {
                    active.color_reported = true;
                    self.views.push((active.ticket, output.to_owned()));
                }
            }
        }

        if let Some(consent) = &mut self.consent {
            paint.view(&mut consent.surface, None, dim, |painter, width, height| {
                consent.consent.paint(painter, width, height);
            });
        }

        if let Some(bind) = &mut self.bind {
            paint.view(&mut bind.surface, None, dim, |painter, width, height| {
                bind.ui.paint(painter, width, height);
            });
        }

        if paint.committed {
            let _ = link.connection.flush();
        }
    }
}

struct OverlayPaint<'a> {
    shm: &'a WlShm,
    queue: &'a EventQueue<State>,
    look: &'a mut Option<Look>,
    text: &'a mut Option<Text>,
    shapes: &'a mut Shapes,
    canvas: &'a mut PixelCanvas,
    redraw: bool,
    committed: bool,
}

impl OverlayPaint<'_> {
    fn view(
        &mut self,
        surface: &mut Surface,
        bounds: Option<Rect>,
        backdrop: impl FnOnce(&mut [u32], Scale, &Look),
        draw: impl FnOnce(&mut Painter<'_>, i32, i32),
    ) -> bool {
        if self.redraw {
            surface.invalidate();
        }

        if !surface.pending() || !surface.available() {
            return false;
        }

        let size = surface.size();
        let (width, height) = (size.width as i32, size.height as i32);
        let scale = surface.scale();
        let look = self.look.get_or_insert_with(Look::load);
        // Opening on a key press must avoid a system font scan.
        let text = self
            .text
            .get_or_insert_with(|| Text::from_look(look).without_fallback_discovery());
        let committed = surface
            .paint(self.shm, &self.queue.handle(), |physical, memory| {
                if let Some(bounds) = bounds {
                    self.canvas.paint_region(
                        physical,
                        memory,
                        bounds.scaled(scale),
                        DIM.premultiplied_argb(),
                        |pixels| {
                            let mut painter = Painter {
                                ui: stilra_ui::Painter::in_region(
                                    pixels,
                                    bounds,
                                    scale,
                                    self.shapes,
                                ),
                                text,
                                theme: &look.theme,
                            };

                            draw(&mut painter, width, height);
                        },
                    );
                    return;
                }

                self.canvas.paint(physical, memory, |pixels| {
                    backdrop(pixels, scale, look);

                    let mut painter = Painter::new(
                        pixels,
                        ((width, height), scale),
                        self.shapes,
                        text,
                        &look.theme,
                    );

                    draw(&mut painter, width, height);
                });
            })
            .unwrap_or(false);

        self.committed |= committed;
        committed
    }
}
