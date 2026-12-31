//! Painting of the host's overlays into shm buffers.
use crate::{
    host::{Active, ActiveBind, ActiveConsent, Host},
    layout::Layout,
    paint::{self, View},
    session::State,
    surface::{Kind, Surface, flush},
};

use stilra_app::{Frost, FrostRegion, PixelCanvas, RegionBackdrop};
use stilra_config::Look;
use stilra_ui::{Brush, Rect, Scale, Shapes, Text, Widgets};
use wayland_client::{EventQueue, protocol::wl_shm::WlShm};

fn dim(pixels: &mut [u32], _: Scale, look: &Look) {
    pixels.fill(look.theme.overlay_scrim.premultiplied_argb());
}

impl Host {
    pub(super) fn paint_all(&mut self, redraw: bool) {
        let _stall = stilra_log::StallGuard::start("portal-picker", "paint", 16);
        let Some(link) = &self.link else {
            return;
        };

        let Some(shm) = &link.state.globals.shm else {
            return;
        };

        let frost = link.state.frost();
        let mut paint = OverlayPaint {
            shm,
            queue: &link.queue,
            look: &self.look,
            text: &mut self.text,
            shapes: &mut self.shapes,
            canvas: &mut self.canvas,
            frost: frost.as_ref(),
            redraw,
            committed: false,
        };

        if let Some(active) = &mut self.active {
            if link.state.feed.seen {
                paint.picker(active, &link.state, self.field_focus == Some(Kind::Picker));
            }

            if let (Some(region), Some(surface)) = (&mut active.region, &mut active.region_surface)
            {
                paint.region(region, surface, &mut active.region_motion);
            }

            if let (Some(color), Some(surface)) = (&active.color, &mut active.color_surface) {
                // Capture needs the output behind the transparent color overlay.
                let committed = paint.view(
                    surface,
                    (None, None),
                    |pixels, _, _| pixels.fill(0),
                    |brush, _, _| color.paint(brush),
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
            paint.consent(consent);
        }

        if let Some(bind) = &mut self.bind {
            paint.bind(bind, self.field_focus == Some(Kind::Bind));
        }

        if let Some(dialog) = &mut self.access {
            let request = &dialog.request;
            let confirm = &dialog.confirm;

            if dialog.motion.frame_due() {
                dialog.surface.invalidate();
            }

            let now = stilra_wlclient::monotonic_ns();
            let sample = dialog.motion.sample(now);
            let tint = [
                stilra_ui::widgets::Decision::Cancel,
                stilra_ui::widgets::Decision::Accept,
            ]
            .map(|choice| dialog.feedback.amount(choice, sample));
            let root = dialog.surface.surface().clone();
            let frost = Some(&mut dialog.frost);
            paint.view(
                &mut dialog.surface,
                (None, frost),
                dim,
                |brush, width, height| {
                    dialog
                        .motion
                        .present(&dialog.feedback, now, &root, &link.queue.handle());
                    let parts = (request, confirm, &dialog.modal);
                    crate::access::AccessDialog::paint(parts, tint, brush, (width, height));
                },
            );
        }

        if paint.committed {
            flush(&link.connection);
        }
    }
}

struct OverlayPaint<'a> {
    shm: &'a WlShm,
    queue: &'a EventQueue<State>,
    look: &'a Look,
    text: &'a mut Option<Text>,
    shapes: &'a mut Shapes,
    canvas: &'a mut PixelCanvas,
    frost: Option<&'a Frost>,
    redraw: bool,
    committed: bool,
}

impl OverlayPaint<'_> {
    fn picker(&mut self, active: &mut Active, state: &State, keyboard: bool) {
        if let Some(surface) = &mut active.surface {
            if self.redraw || active.motion.frame_due() {
                surface.invalidate();
            }

            if surface.pending() && surface.available() {
                let catalog = &state.feed.catalog;
                let size = surface.size();
                let (width, height) = (size.width as i32, size.height as i32);
                let layout = Layout::new(width, height, &active.model, catalog);
                let surface_bounds = Rect::new(0, 0, width, height);
                let bounds = layout.paint_bounds(&active.model);
                let bounds = bounds.inset(-8).intersection(surface_bounds);
                let now = stilra_wlclient::monotonic_ns();
                let sample = active.motion.sample(now);
                let root = surface.surface().clone();
                let queue = self.queue.handle();
                self.view(surface, (Some(bounds), None), dim, |brush, _, _| {
                    active
                        .motion
                        .present(&active.pointer.feedback, now, &root, &queue);
                    let view = View {
                        model: &active.model,
                        catalog,
                        layout: &layout,
                        images: &state.thumbs.images,
                        hover: active.pointer.hover,
                        feedback: &active.pointer.feedback,
                        now: sample,
                        keyboard,
                    };

                    paint::paint(brush, &view);
                });
            }
        }
    }

    fn bind(&mut self, bind: &mut ActiveBind, keyboard: bool) {
        let queue = self.queue.handle();

        if bind.motion.frame_due() {
            bind.surface.invalidate();
        }

        let now = stilra_wlclient::monotonic_ns();
        let sample = bind.motion.sample(now);
        let root = bind.surface.surface().clone();
        let frost = Some(&mut bind.frost);
        self.view(
            &mut bind.surface,
            (None, frost),
            dim,
            |brush, width, height| {
                bind.motion.present(&bind.ui.feedback, now, &root, &queue);
                bind.ui.paint(brush, width, height, keyboard, sample);
            },
        );
    }

    fn consent(&mut self, consent: &mut ActiveConsent) {
        if consent.motion.frame_due() {
            consent.surface.invalidate();
        }

        let now = stilra_wlclient::monotonic_ns();
        let sample = consent.motion.sample(now);
        let root = consent.surface.surface().clone();
        let queue = self.queue.handle();
        let frost = Some(&mut consent.frost);
        self.view(
            &mut consent.surface,
            (None, frost),
            dim,
            |brush, width, height| {
                consent
                    .motion
                    .present(&consent.consent.feedback, now, &root, &queue);
                consent.consent.paint(brush, width, height, sample);
            },
        );
    }

    fn region(
        &mut self,
        region: &crate::region_ui::RegionUi,
        surface: &mut Surface,
        motion: &mut stilra_app::pointer::Motion,
    ) {
        if motion.frame_due() {
            surface.invalidate();
        }

        let now = stilra_wlclient::monotonic_ns();
        let sample = motion.sample(now);
        let root = surface.surface().clone();
        let queue = self.queue.handle();

        self.view(
            surface,
            (None, None),
            |pixels, scale, look| {
                pixels.fill(0);
                region.paint_scrim(pixels, scale, look.theme.region_scrim);
            },
            |brush, _, _| {
                motion.present(&region.feedback, now, &root, &queue);
                region.paint(brush, sample);
            },
        );
    }

    fn view(
        &mut self,
        surface: &mut Surface,
        (bounds, frost): (Option<Rect>, Option<&mut FrostRegion>),
        backdrop: impl FnOnce(&mut [u32], Scale, &Look),
        draw: impl FnOnce(&mut Brush, i32, i32),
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
        let look = self.look;
        // Opening the overlay must avoid a system font scan.
        let text = self
            .text
            .get_or_insert_with(|| Text::new(&look.font, &look.mono).without_fallback_discovery());
        let queue = self.queue.handle();
        let root = surface.surface().clone();

        let region = bounds.unwrap_or(Rect::new(0, 0, width, height));
        let paint = |pixels: &mut [u32], shapes: &mut Shapes| {
            Widgets::new(text, &look.theme, shapes).draw(pixels, region, scale, |brush| {
                draw(brush, width, height);
            });
        };

        let committed = if let Some(bounds) = bounds {
            surface.paint_region(
                self.shm,
                &queue,
                self.canvas,
                RegionBackdrop {
                    region: bounds,
                    color: look.theme.overlay_scrim.premultiplied_argb(),
                },
                |pixels| {
                    self.shapes.begin_frost(false);
                    paint(pixels, self.shapes);
                },
            )
        } else {
            surface.paint(self.shm, &queue, |physical, memory| {
                self.canvas.paint(physical, memory, |pixels| {
                    backdrop(pixels, scale, look);

                    let paint = |shapes: &mut Shapes| paint(pixels, shapes);

                    // Dialog cards are glass: publish their silhouettes for blur.
                    match (self.frost, frost) {
                        (Some(frost), Some(region)) => {
                            let target = (region, &root, &queue);
                            frost.paint(target, self.shapes, true, paint);
                        }
                        _ => {
                            self.shapes.begin_frost(false);
                            paint(self.shapes);
                        }
                    }
                });
            })
        }
        .unwrap_or(false);

        self.committed |= committed;
        committed
    }
}
