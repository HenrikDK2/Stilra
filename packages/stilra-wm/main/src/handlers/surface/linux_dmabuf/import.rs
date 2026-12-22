mod host_copy;

use super::Image;
use crate::{
    render::direct::DirectPresent,
    state::{State, Surface},
    trace::Event,
};

use std::os::fd::AsFd;
use stilra_sys_dmabuf::dmabuf::{Access, sync_end, sync_start};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_core::layout::Rect;

impl Image {
    fn profile_readback(&self, surface: u32) -> Option<stilra_trace::profile::Span> {
        stilra_trace::profile::span!(
            "surface-readback",
            [
                surface.into(),
                u32::from_le_bytes(self.format).into(),
                self.modifier,
                u64::from(self.map.is_none())
            ]
        )
    }

    fn warn_copy(&self, surface: u32, reason: &str) {
        stilra_log::warn!(
            "dmabuf",
            surface = surface,
            format = self.format,
            modifier = self.modifier,
            planes = self.metadata.len() + 1,
            "dma-buf copy failed: {reason}"
        );
    }

    pub(super) fn import_cpu(&self, surface: &mut Surface, w: i32, h: i32, new: bool) -> bool {
        let new_image = new;
        let stride = w as usize * 4;
        let copied = surface
            .dma
            .active_copy
            .as_ref()
            .and_then(|copy| Some((copy.pixels().ok()??, copy.stride())));

        self.resize_pixels(
            &mut surface.image.pixels,
            stride * h as usize,
            new_image && copied.is_some(),
        );
        let _readback = copied.and_then(|_| self.profile_readback(surface.id));
        let fallback = self.map.is_none() && copied.is_none();
        let recovered = surface.dma.fallback.replace(fallback);

        if fallback && !recovered {
            self.warn_copy(surface.id, "no readable mapping or completed host copy");
        }

        if new_image || fallback || recovered {
            surface.damage.clear();
            surface.damage.add(Rect::new(0, 0, w, h));
        }

        surface
            .image
            .solid_rows
            .resize(if surface.image.alpha { h as usize } else { 0 }, None);

        // Y'CbCr without a mapping or a host copy shows the placeholder below.
        if let Some(yuv) = &self.yuv
            && !fallback
        {
            let copy = surface.dma.active_copy.take();
            let pixels = copy.as_ref().and_then(|copy| copy.pixels().ok()?);
            let ok = self.import_yuv(yuv, surface, (w, h), pixels);
            surface.dma.active_copy = copy;

            return ok;
        }

        if self.map.is_some() && sync_start(self.fd.as_fd(), Access::Read).is_err() {
            return false;
        }

        let mut ok = true;

        for rect in surface.damage.iter() {
            let rect = rect.clip(Rect::new(0, 0, w, h));

            if rect.w == 0 || rect.h == 0 {
                continue;
            }

            ok &= self.copy_rect(&mut surface.image, rect, stride, copied);
        }

        if self.map.is_some() {
            ok &= sync_end(self.fd.as_fd(), Access::Read).is_ok()
        }

        ok
    }
}

impl State {
    /// `retain` keeps the buffer as a direct-present lease instead of copying its pixels.
    pub(crate) fn import_dma(&mut self, index: usize, buffer: &WlBuffer, retain: bool) -> bool {
        let _tag = stilra_sys_profiling::heap_profile::Tag::new(
            stilra_sys_profiling::heap_profile::Subsystem::Dmabuf,
        );

        let Some(image) = buffer.data::<Image>() else {
            return false;
        };

        let (w, h) = self.import_size(index, (image.width, image.height));
        let surface = &mut self.surfaces[index];
        let alpha = image.alpha();
        let ten_bit = image.ten_bit();
        let old_image = (
            surface.image.w,
            surface.image.h,
            surface.image.alpha,
            surface.image.ten_bit,
        );
        let new_image = !surface.mapped || old_image != (w, h, alpha, ten_bit);
        surface.image.alpha = alpha;
        surface.image.ten_bit = ten_bit;
        surface.image.w = w;
        surface.image.h = h;

        let retain_pixels = std::mem::take(&mut surface.dma.retain_pixels);

        let sampled = !retain && crate::gpu::dmabuf::sampled(&mut self.render.gpu, surface, buffer);

        if old_image != (surface.image.w, surface.image.h, alpha, ten_bit)
            && let Some(rect) = surface.rect
        {
            self.dirty.add(rect);
        }

        if retain {
            crate::gpu::dmabuf::stop_sampling(&mut self.render.gpu, surface.id);
            self.hold_dma(index, buffer, new_image);
        } else if sampled {
            surface.dma.replace_placeholder(false);

            if *surface.current_color() != stilra_color::ColorDescription::default() {
                self.trace
                    .push(Event::Number("dmabuf-gpu-color", surface.id.into()));
            }
        } else if !retain_pixels {
            if !image.import(surface, w, h, new_image) {
                image.warn_copy(surface.id, "buffer or synchronization is unreadable");
                surface.obj.post_error(0u32, "unreadable dma-buffer");
                return false;
            }

            crate::render::direct::trace_import(&mut self.trace, surface.id);
        }

        let surface = &self.surfaces[index];

        if surface.dma.placeholder() {
            self.trace
                .push(Event::Number("dmabuf-copy-failed", surface.id.into()));
        }

        self.trace.push(Event::Dmabuf(
            surface.id,
            image.format,
            image.modifier,
            image.exporter.clone(),
            image.map.is_some(),
        ));

        true
    }

    /// Lease a direct-present candidate instead of copying it; readers copy only when
    /// they need pixels (`Surface::restore_direct`, dumps, window capture).
    fn hold_dma(&mut self, index: usize, buffer: &WlBuffer, new_image: bool) {
        let output = self.bounds();
        let surface = &mut self.surfaces[index];
        let recovered = surface.dma.replace_placeholder(false);

        if new_image || recovered {
            surface.damage.clear();
            surface
                .damage
                .add(Rect::new(0, 0, surface.image.w, surface.image.h));
        }

        let replaced = surface
            .held
            .as_ref()
            .is_none_or(|old| old.buffer() != buffer);

        if replaced && surface.damage.is_empty() {
            self.dirty.add(output);
        }

        surface.held = DirectPresent::from_dmabuf(buffer);
        surface.image.hdr = None;
    }
}
