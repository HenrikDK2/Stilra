use super::{State, Surface};
use std::cell::{Cell, RefCell};
use wm_core::layout::Rect;

/// The occluded surfaces of the last frame, keyed by what they depend on.
#[derive(Default)]
pub(crate) struct Occlusion {
    cached: RefCell<Option<(u64, Vec<u32>)>>,
    /// The buffer `occluded_ids` fills; `recycle` hands it back, so the callback loop
    /// allocates nothing per frame.
    scratch: Cell<Vec<u32>>,
    /// Full commits applied so far: any of them may change a surface's cover.
    pub(crate) commits: u64,
}

/// A 64-bit multiplicative hash of the occlusion inputs.
#[derive(Default)]
struct Mix(u64);

impl Mix {
    fn add(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn rect(&mut self, rect: Option<Rect>) {
        match rect {
            Some(r) => {
                self.add(1);
                self.add(r.x as u64 ^ (r.y as u64) << 32);
                self.add(r.w as u64 ^ (r.h as u64) << 32);
            }
            None => self.add(0),
        }
    }
}

impl Occlusion {
    /// Return an `occluded_ids` result for reuse by the next call.
    pub(crate) fn recycle(&self, ids: Vec<u32>) {
        self.scratch.set(ids);
    }
}

impl State {
    pub fn pending_callbacks(&self) -> bool {
        if self.dma_release.pending()
            // Running animations advance on the frame clock.
            || self.render.anim.active()
            || self.render.night.fading()
            || self.white_ease_active()
            || self.idle.veil.fading()
        {
            return true;
        }

        let overview = self.render.anim.overview.visible();
        let cursor = self.cursor.surface();
        let mut waiting_placed = false;

        for surface in &self.surfaces {
            if surface.rect.is_some() {
                if surface.timing.ready || surface.ready_feedback() {
                    return true;
                }

                waiting_placed |= surface.committed_callbacks > 0;
            } else if surface.committed_callbacks > 0
                && (overview && surface.mapped || cursor == Some(&surface.obj))
            {
                return true;
            }
        }

        if !waiting_placed {
            return false;
        }

        let hidden = self.occluded_ids();
        let pending = self.surfaces.iter().any(|surface| {
            surface.rect.is_some()
                && surface.committed_callbacks > 0
                && !hidden.contains(&surface.id)
        });
        self.occlusion.recycle(hidden);

        pending
    }

    /// Ids of surfaces with frame callbacks waiting that nothing of can show: opaque
    /// surfaces above cover their whole image. A throttled surface gets its callbacks on
    /// the frame that uncovers it, because uncovering is damage. Partially visible,
    /// captured, animated and translucent-covered surfaces keep their callbacks.
    ///
    /// The occluded set of all placed surfaces is cached between frames while nothing it
    /// depends on changes (`Occlusion`), so a callback loop does not rebuild it per draw.
    ///
    /// Pass the result to `Occlusion::recycle` when done with it.
    pub(crate) fn occluded_ids(&self) -> Vec<u32> {
        let mut hidden = self.occlusion.scratch.take();
        hidden.clear();

        if self.render.anim.moving() || self.render.anim.active() {
            return hidden;
        }

        let waiting =
            |surface: &&Surface| surface.rect.is_some() && surface.committed_callbacks > 0;

        if !self.surfaces.iter().any(|surface| waiting(&surface)) {
            return hidden;
        }

        let Some(key) = self.occlusion_key() else {
            hidden.extend(self.occluded_where(waiting));
            return hidden;
        };

        let mut cache = self.occlusion.cached.borrow_mut();

        if cache.as_ref().is_none_or(|(cached, _)| *cached != key) {
            let all = self
                .occluded_where(|surface| surface.rect.is_some())
                .collect();
            *cache = Some((key, all));
        }

        let all = &cache.as_ref().unwrap().1;
        hidden.extend(
            self.surfaces
                .iter()
                .filter(waiting)
                .filter(|surface| all.contains(&surface.id))
                .map(|surface| surface.id),
        );

        if super::commit_fast::verify() {
            assert_eq!(
                hidden,
                self.occluded_where(waiting).collect::<Vec<_>>(),
                "cached occlusion is stale"
            );
        }

        hidden
    }

    fn occluded_where<'a>(
        &'a self,
        filter: impl Fn(&&Surface) -> bool + Clone + 'a,
    ) -> impl Iterator<Item = u32> + 'a {
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds: self.bounds(),
            background: self.desktop_pixel(),
        };

        let targets = self.surfaces.iter().filter(filter);
        // Streaming avoids building a stack for one callback, or when a blanked
        // output can cover an entire image before we even look at the stack.
        let stack =
            (self.idle.outputs_off.is_empty() && targets.clone().nth(1).is_some()).then(|| {
                scene
                    .ordered()
                    .filter(|s| s.rect.is_some())
                    .collect::<Vec<_>>()
            });

        let mut open = Vec::new();
        let mut next = Vec::new();
        targets
            .filter(move |surface| match &stack {
                Some(ordered) => {
                    self.occluded(surface, ordered.iter().copied(), &mut open, &mut next)
                }
                None => self.occluded(surface, scene.ordered(), &mut open, &mut next),
            })
            .map(|surface| surface.id)
    }

    /// What the occluded set depends on, or `None` while damage is pending: every visible
    /// change is damage, so a frame with none changed nothing a surface's cover depends
    /// on except what is hashed here (placement, commits, capture and plane state).
    fn occlusion_key(&self) -> Option<u64> {
        if !self.dirty.is_empty() {
            return None;
        }

        let bounds = self.bounds();
        let mut key = Mix::default();
        key.add(self.occlusion.commits);
        key.add(u64::from(self.render.effects_enabled));
        key.rect(Some(bounds));

        for id in &self.idle.outputs_off {
            key.add(u64::from(*id) | 1 << 40);
        }

        for surface in &self.surfaces {
            key.add(u64::from(surface.id));
            key.rect(surface.rect);
            key.rect(surface.geometry);
            key.add(surface.stack as u64);
            key.add(surface.image_w as u64 ^ (surface.image_h as u64) << 32);
            key.add(
                u64::from(surface.mapped)
                    | u64::from(surface.alpha) << 1
                    | u64::from(surface.visual.is_some()) << 2
                    | u64::from(surface.border) << 3
                    | u64::from(surface.stack_root.is_some()) << 4
                    | u64::from(self.capture.watches_surface(surface.id)) << 5
                    | u64::from(self.capture.exclude.hides(surface.id)) << 6
                    | u64::from(self.overlay_shows(surface.id)) << 7
                    | u64::from(surface.border_color[3]) << 8,
            );
        }

        Some(key.0)
    }

    fn occluded<'a>(
        &self,
        target: &Surface,
        stack: impl Iterator<Item = &'a Surface>,
        open: &mut Vec<Rect>,
        next: &mut Vec<Rect>,
    ) -> bool {
        if target.visual.is_some()
            || self.capture.watches_surface(target.id)
            || self.capture.exclude.hides(target.id)
            || self.overlay_shows(target.id)
        {
            return false;
        }

        let image = target.buffer_rect().clip(target.content());
        let image = image.clip(self.bounds());

        if image.w <= 0 || image.h <= 0 {
            return false;
        }

        // A blanked output covers its part of the image like an opaque window.
        let blanked = self
            .outputs
            .iter()
            .filter(|output| self.idle.outputs_off.contains(&output.id))
            .map(|output| output.canvas.clip(image))
            .filter(|area| !area.is_empty());
        let above = stack
            .skip_while(|surface| surface.id != target.id)
            .skip(1)
            // Both the content and the opaque border lie inside the tile.
            .filter(|surface| {
                surface
                    .rect
                    .is_some_and(|tile| !tile.clip(image).is_empty())
            })
            .filter_map(|surface| {
                crate::render::visibility::occluder(
                    self,
                    surface,
                    image,
                    self.render.effects_enabled,
                )
            });

        // Allocate only for partial coverage. Reuse the fragments across targets.
        open.clear();

        for cover in blanked.chain(above) {
            if cover == image {
                return true;
            }

            if open.is_empty() {
                open.push(image);
            }

            next.clear();

            for piece in open.iter() {
                next.extend(piece.subtract(cover));
            }

            std::mem::swap(open, next);

            if open.is_empty() {
                return true;
            }
        }

        false
    }

    pub fn callbacks(&mut self, headless_hz: Option<u32>) {
        // arg1 is `callbacks-throttled`: callbacks held back this tick (hidden surfaces).
        let mut callbacks = stilra_trace::profile::span!("frame-callbacks");
        let mut throttled = 0_u64;
        let frame =
            crate::handlers::presentation::Frame::software(&mut self.presentation_seq, headless_hz);
        let now = (frame.ns / 1_000_000) as u32;
        let overview = self.render.anim.overview.visible();

        if headless_hz.is_some() {
            self.submit_feedback();
        }

        let hidden = self.occluded_ids();
        let cursor = self.cursor.surface();

        for s in &mut self.surfaces {
            frame.complete_on(s, &self.wl_outputs, s.output, &mut self.trace);
            let pointer = cursor == Some(&s.obj);

            if (s.rect.is_some() && !hidden.contains(&s.id)) || overview && s.mapped || pointer {
                for cb in s
                    .callbacks
                    .drain(..std::mem::take(&mut s.committed_callbacks))
                {
                    cb.done(now)
                }
            } else {
                throttled += s.committed_callbacks as u64;
            }
        }

        self.occlusion.recycle(hidden);

        if let Some(span) = &mut callbacks {
            span.set_arg(1, throttled);
        }
    }
}
