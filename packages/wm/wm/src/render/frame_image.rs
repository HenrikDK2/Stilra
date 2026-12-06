use super::visibility::FrameImage;

impl FrameImage {
    // Restoring the surface's storage leaves the same opaque image in the frame.
    pub(super) fn full_window(self, bounds: super::Rect) -> Option<u32> {
        (self.buffer == bounds && self.visible == bounds).then_some(self.id)
    }
}

impl super::State {
    pub(super) fn top_frame_image(&self) -> Option<FrameImage> {
        if self.gpu.is_some()
            || self.effects_enabled
            || self.hdr_active
            || self.banner.is_some()
            || self.bell_flash_rect().is_some()
            || self.veil_active()
            || self.anim.moving()
        {
            return None;
        }

        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds: self.bounds(),
            background: self.desktop_pixel(),
            pixel_pool: self.pixel_pool.as_ref(),
        };

        let top = scene.ordered().filter(|s| s.rect.is_some()).last()?;

        // Compose must save the pixels under hidden capture content.
        if self.capture.exclude.hides(top.id) {
            return None;
        }

        // Padding repeats the buffer's edge pixels from the surface's own storage.
        if super::pad::active(top) {
            return None;
        }

        // A resampled surface keeps its physical image for the next damaged commit.
        if top.scaling.placement.is_some() {
            return None;
        }

        let visible = super::image_rect(top).clip(scene.bounds);

        (top.mapped
            && !top.alpha
            && !top.ten_bit
            && top.color.is_none()
            && top.hdr.is_none()
            && visible.w > 0
            && visible.h > 0)
            .then(|| FrameImage {
                id: top.id,
                buffer: top.buffer_rect(),
                visible,
            })
    }

    pub(crate) fn restore_frame_image(&mut self) {
        let Some(image) = self.frame_image.take() else {
            return;
        };

        let Some(s) = self
            .surfaces
            .iter_mut()
            .find(|s| s.id == image.id && s.mapped)
        else {
            return;
        };
        image.expand_margins(&mut s.pixels);
        let r = image.visible;
        let src = (r.y as usize * self.w as usize + r.x as usize) * 4;
        let dst = ((r.y - image.buffer.y) as usize * image.buffer.w as usize
            + (r.x - image.buffer.x) as usize)
            * 4;
        stilra_sys::memory::copy_opaque(
            &mut s.pixels[dst..],
            image.buffer.w as usize * 4,
            &self.frame[src..],
            self.w as usize * 4,
            r.w as usize * 4,
            r.h as usize,
        );
    }

    #[expect(
        clippy::items_after_statements,
        reason = "quality backlog: move local items"
    )]
    pub(crate) fn commit_frame_image(&mut self, index: usize) -> Option<FrameImage> {
        let s = &self.surfaces[index];

        if s.pending.is_none() {
            if self.frame_image.is_some_and(|image| image.id == s.id) && s.color.is_some() {
                self.restore_frame_image();
            }

            return None;
        }

        // Changing another surface cannot overwrite this one until compose.
        if self.frame_image.is_some_and(|image| image.id != s.id) {
            return None;
        }

        // Detaching discards both the visible image and its clipped margins.
        if s.pending.as_ref().is_some_and(Option::is_none) {
            self.frame_image = None;
            return None;
        }

        use wayland_server::Resource;
        let buffer = s
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|b| b.data::<crate::handlers::Buffer>());
        let same_format = buffer.is_some_and(|b| {
            !b.alpha && !b.ten_bit && b.w.min(self.w) == s.image_w && b.h.min(self.h) == s.image_h
        });
        // A clean output already holds every undamaged visible pixel.
        let direct = self.top_frame_image().filter(|image| {
            image.id == s.id
                && same_format
                && (self.frame_image == Some(*image) || self.dirty.is_empty())
        });

        if self.frame_image != direct {
            let alignment = direct
                .zip(buffer)
                .and_then(|(image, buffer)| image.alignment(self.w, buffer));
            self.restore_frame_image();

            if let Some((dst, src)) = alignment {
                self.frame.align_view(dst, src);
            }

            self.frame_image = direct;
        }

        direct
    }

    pub(super) fn compose_frame_image(&mut self) -> bool {
        let Some(image) = self.frame_image else {
            return false;
        };

        if self.top_frame_image() != Some(image)
            || !self.dirty.iter().all(|r| r.clip(image.visible) == r)
        {
            self.restore_frame_image();
            return false;
        }

        let changed = !self.dirty.is_empty();
        super::output_color::convert(self);
        self.capture.record(&self.dirty);
        self.host.record_damage(&self.dirty);
        self.dirty.clear();

        changed
    }
}
