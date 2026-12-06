pub(crate) mod animation;
pub(crate) mod effects;
pub(crate) mod gpu;
pub(crate) mod hdr_surface;
pub(crate) mod visibility;
use crate::state::{State, Surface};
use wm_core::layout::Rect;
pub(crate) mod animated;
pub(crate) mod color_control;
mod damage;
pub(crate) mod direct;
pub(crate) mod direct_source;
mod hdr_icc;
pub(crate) mod night_light;
pub(crate) mod output_color;
pub(crate) mod output_icc;
mod parallel;
mod plane_lease;
pub(crate) mod planes;
pub(crate) mod sdr_output;
pub use damage::Damage;
mod fill;
mod first_buffer;
mod frame_image;
mod margins;
use fill::{clear_around, fill};
pub(crate) use fill::{edges, strips};

mod limited;
mod pad;
mod paint;
pub(crate) mod tile_preview;
use paint::{clear_background, image_rect, paint};
use tile_preview::paint_tile_preview;

impl State {
    pub fn compose(&mut self) -> bool {
        let _compose = stilra_trace::profile::span!("compose");
        let start = crate::diagnostics::Frames::start(self.presentation_clock);
        let changed = self.compose_pixels();

        self.log_compose(start);

        changed
    }

    fn compose_pixels(&mut self) -> bool {
        if self.presented.is_some() {
            if self.first_buffer.is_some() {
                self.import_first_buffer(false);
            }

            let changed = !self.dirty.is_empty();
            self.capture.record(&self.dirty);
            self.dirty.clear();
            return changed;
        }

        self.ensure_software_frame();
        self.materialize_visible_scaled_pixels();

        if self.first_buffer.is_some()
            && let Some(visible) = self.import_first_buffer(true)
        {
            return self.compose_scene::<false>(Some(visible), None);
        }

        let frame_image = self.frame_image;

        if self.compose_frame_image() {
            return true;
        }

        hdr_surface::plan(self);

        if self.effects_enabled {
            self.compose_scene::<true>(None, None)
        } else {
            self.compose_scene::<false>(
                None,
                frame_image.and_then(|image| image.full_window(self.bounds())),
            )
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    fn compose_scene<const EFFECTS: bool>(
        &mut self,
        imported: Option<Rect>,
        restored: Option<u32>,
    ) -> bool {
        if EFFECTS && self.dirty.is_empty() {
            return false;
        }

        let bounds = self.bounds();
        let background = self.desktop_pixel();
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds,
            background,
            pixel_pool: self.pixel_pool.as_ref(),
        };

        if EFFECTS {
            self.backdrop
                .geometry(scene, &mut self.dirty, &self.dma_poll, &mut self.trace);
        }

        let mut changed = imported.is_some();
        let tile_preview = self.tile_preview_bounds();
        let split = tile_preview.is_some();

        let floats = if !EFFECTS && self.model.stack().next().is_some() {
            &self.surfaces[..]
        } else {
            &[]
        };

        for r in self.dirty.iter().enumerate().flat_map(|(i, r)| {
            let previous = if floats.is_empty() {
                &[]
            } else {
                self.dirty.previous(i)
            };
            visibility::pieces(
                r.clip(bounds),
                floats,
                previous.iter().chain(imported.as_ref()),
            )
        }) {
            if r.w == 0 || r.h == 0 {
                continue;
            }

            changed = true;

            // An opaque overlay plane hides everything composed here.
            if self.plane_covers(r) {
                continue;
            }

            let stride = self.w as usize;
            let mut painted: Option<Rect> = None;
            // Start at the highest surface that supplies every damaged pixel.
            let first = scene
                .ordered()
                .filter(|s| {
                    // Pixels under content hidden from captures must be composed.
                    if self.capture.exclude.hides(s.id) || self.overlay_shows(s.id) {
                        return false;
                    }

                    // Animated windows blend and move; they never cover.
                    if s.visual.is_some() {
                        return false;
                    }

                    let opaque_border = !s.border || s.border_color[3] == 255;

                    if !EFFECTS
                        && s.stack_root.is_some()
                        && let Some(tile) = s.rect
                    {
                        let inside = r.clip(s.content());
                        return tile.clip(r) == r
                            && (opaque_border || inside == r)
                            && (inside.w == 0
                                || inside.h == 0
                                || image_rect(s).clip(inside) == inside
                                    && visibility::opaque_image(s, inside));
                    }

                    let opaque = !s.alpha && (!EFFECTS || s.full_opacity());
                    let cached = EFFECTS
                        && (s.effects.blur != 0 || s.effects.frost != 0)
                        && s.blur_covers(r);
                    (opaque || cached)
                        && s.rect.is_some_and(|tile| {
                            let image = image_rect(s);
                            image.clip(r) == r
                                || s.border
                                    && opaque_border
                                    && tile.clip(r) == r
                                    && image == tile.inset_by(s.border_width())
                        })
                })
                .last()
                .map(|s| s.id);
            let mut covered = first.is_some();

            for layer in -2..=3 + i8::from(split) {
                paint_tile_preview(
                    tile_preview.filter(|_| layer == 1 && !covered),
                    (&mut self.frame, stride),
                    r,
                    &mut painted,
                    background,
                );

                for s in scene.paint_stage(layer, split) {
                    if covered {
                        covered = first != Some(s.id);

                        if covered {
                            continue;
                        }
                    }

                    // An overlay plane shows a surface above the composed frame.
                    let composed = s.visual.map(animated::Visual::visible).or(s.rect);

                    let Some(tile) = composed.filter(|_| !self.overlay_shows(s.id)) else {
                        continue;
                    };

                    let area = tile.clip(r);

                    if area.w == 0 || area.h == 0 {
                        continue;
                    }

                    let _paint_time = self.frame_log.time_surface(s.id);

                    if let Some(visual) = s.visual {
                        let opacity = if EFFECTS { s.effects.opacity } else { 100 };
                        let visual = animated::Visual {
                            opacity: (u16::from(visual.opacity) * u16::from(opacity) / 100) as u8,
                            ..visual
                        };

                        let picture = animated::Picture::of(s, visual.base);
                        let under = painted.unwrap_or_else(|| {
                            let cover = if self.capture.exclude.is_empty() {
                                picture.opaque_cover(visual, area)
                            } else {
                                Rect::default()
                            };
                            clear_around(&mut self.frame, stride, r, cover, background);
                            r
                        });
                        self.capture.stash(s.id, area, &self.frame, self.w, None);
                        animated::paint(
                            &mut self.frame,
                            stride,
                            &picture,
                            visual,
                            area,
                            &mut self.anim.scratch,
                        );
                        painted = Some(under.union(area));
                        continue;
                    }

                    let on_background = if let Some(prev) = painted {
                        let overlap = prev.clip(area);
                        overlap.w == 0 || overlap.h == 0
                    } else {
                        if EFFECTS || first.is_none() {
                            clear_background(&mut self.frame, stride, r, area, s, background);
                        }

                        true
                    };

                    let under = on_background.then_some(background);
                    self.capture.stash(s.id, area, &self.frame, self.w, under);

                    if EFFECTS && s.blur_limited() {
                        limited::Limited {
                            backdrop: &mut self.backdrop,
                            scene,
                            frame: &mut self.frame,
                            stride,
                            trace: &mut self.trace,
                        }
                        .paint(s, tile, area, under);
                    } else if EFFECTS || !paint::reuses_frame(restored, painted, area, bounds, s) {
                        let prepared = EFFECTS
                            && (s.effects.blur != 0 || s.effects.frost != 0)
                            && self.backdrop.paint(
                                scene,
                                s,
                                area,
                                &mut self.frame,
                                stride,
                                &mut self.trace,
                            )
                            || EFFECTS && scene.paint_exposed(s, area, &mut self.frame, stride);
                        paint::<EFFECTS>(&mut self.frame, stride, s, tile, area, under, prepared);
                    }

                    painted = Some(painted.map_or(area, |prev| prev.union(area)));
                }

                // Closing snapshots sit above the windows they leave behind.
                if layer == i8::from(split) && !covered {
                    for ghost in &self.anim.ghosts {
                        let Some(visual) = ghost.drawn else { continue };
                        let area = visual.tile.clip(r);

                        if area.w == 0 || area.h == 0 {
                            continue;
                        }

                        let under =
                            animated::beneath(&mut self.frame, stride, r, painted, background);
                        animated::paint(
                            &mut self.frame,
                            stride,
                            &ghost.picture(),
                            visual,
                            area,
                            &mut self.anim.scratch,
                        );
                        painted = Some(under.union(area));
                    }
                }
            }

            if painted.is_none() {
                fill(&mut self.frame, stride, r, background);
            }

            if let Some(banner) = self.banner.as_ref().filter(|_| !self.session_lock.locked()) {
                let area = banner.rect.clip(r);
                self.capture
                    .stash(crate::capture::BANNER, area, &self.frame, self.w, None);
                banner.paint(&mut self.frame, self.w, r);
            }

            let flash = self.bell_flash_rect();
            paint::bell(&mut self.frame, stride, r, flash, self.theme.bell_flash);
        }
        output_color::convert(self);
        self.host.record_damage(&self.dirty);
        self.capture.record(&self.dirty);
        self.dirty.clear();

        if changed && !EFFECTS {
            self.reclaim_exposed_image();
        }

        changed
    }
}
