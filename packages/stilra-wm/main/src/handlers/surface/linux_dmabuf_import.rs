use super::Image;
use crate::{
    render::direct::DirectPresent,
    state::{PixelStorage, State, Surface},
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

    fn resize_pixels(&self, pixels: &mut PixelStorage, len: usize, full_host_copy: bool) {
        if pixels.len() == len {
            return;
        }

        if full_host_copy && self.map.is_none() && matches!(&self.format, b"AR24" | b"XR24") {
            pixels.resize_for_full_overwrite(len);
        } else {
            *pixels = PixelStorage::new(len);
        }
    }

    fn copy_packed_host_rows(
        &self,
        pixels: &mut PixelStorage,
        solid_rows: &mut [Option<[u8; 4]>],
        rect: Rect,
        stride: usize,
        copied: Option<(&[u8], usize)>,
    ) -> bool {
        let Some((source, pitch)) = copied else {
            return false;
        };

        if self.map.is_some()
            || self.inverted
            || !matches!(&self.format, b"AR24" | b"XR24")
            || pitch != stride
            || rect.x != 0
            || rect.w as usize * 4 != stride
        {
            return false;
        }

        let rows = rect.y as usize..(rect.y + rect.h) as usize;

        // These rows are replaced in full, so any cached solid colors can be discarded.
        if let Some(colors) = solid_rows.get_mut(rows.clone()) {
            colors.fill(None);
        }

        let bytes = rows.start * stride..rows.end * stride;
        pixels[bytes.clone()].copy_from_slice(&source[bytes]);

        true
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
            &mut surface.pixels,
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
            .solid_rows
            .resize(if surface.alpha { h as usize } else { 0 }, None);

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

            if self.copy_packed_host_rows(
                &mut surface.pixels,
                &mut surface.solid_rows,
                rect,
                stride,
                copied,
            ) {
                continue;
            }

            expand_solid_rows(&mut surface.pixels, &mut surface.solid_rows, rect, stride);

            // One kernel copy per rectangle: a call per row costs a syscall per row,
            // 3.5 ms for a 1080p frame.
            if let Some(map) = &self.map
                && !self.inverted
            {
                let start = self.offset + self.stride * rect.y as usize + rect.x as usize * 4;
                let dest = &mut surface.pixels[rect.y as usize * stride + rect.x as usize * 4..];
                let width = rect.w as usize * 4;
                let rows = rect.h as usize;
                if map.copy_rows(start, self.stride, dest, stride, width, rows) {
                    self.normalize_channels(dest, stride, width, rows);
                } else {
                    ok = false;
                }

                continue;
            }

            for y in rect.y..rect.y + rect.h {
                let row = &mut surface.pixels[y as usize * stride..(y as usize + 1) * stride];
                let dest = &mut row[rect.x as usize * 4..(rect.x + rect.w) as usize * 4];

                let source_y = if self.inverted {
                    self.height - 1 - y
                } else {
                    y
                } as usize;

                if let Some(map) = &self.map {
                    let start = self.offset + self.stride * source_y + rect.x as usize * 4;
                    if !map.copy_rows(start, self.stride, dest, stride, dest.len(), 1) {
                        ok = false;
                        continue;
                    }
                } else if let Some((pixels, pitch)) = copied {
                    let start = source_y * pitch + rect.x as usize * 4;
                    dest.copy_from_slice(&pixels[start..start + dest.len()]);
                } else {
                    dest.as_chunks_mut::<4>().0.fill(if surface.ten_bit {
                        [0, 0, 0, 0xc0]
                    } else {
                        [0, 0, 0, 0xff]
                    });
                }

                self.normalize_channels(dest, dest.len(), dest.len(), 1);
            }
        }

        if self.map.is_some() {
            ok &= sync_end(self.fd.as_fd(), Access::Read).is_ok()
        }

        ok
    }
}

fn expand_solid_rows(
    pixels: &mut PixelStorage,
    colors: &mut [Option<[u8; 4]>],
    rect: Rect,
    stride: usize,
) {
    for y in rect.y as usize..(rect.y + rect.h) as usize {
        if let Some(color) = colors.get_mut(y).and_then(Option::take) {
            let row = &mut pixels[y * stride..(y + 1) * stride];
            row.as_chunks_mut::<4>().0.fill(color);
        }
    }
}

impl Image {
    /// Convert a copied RGB rectangle to the compositor's channel order.
    /// Both Vulkan transfers and mapped reads preserve the client's bytes.
    pub(crate) fn normalize_channels(
        &self,
        dst: &mut [u8],
        stride: usize,
        width: usize,
        rows: usize,
    ) {
        if width == 0 {
            return;
        }

        // ABGR2101010 words: exchange the red and blue fields.
        if matches!(&self.format, b"AB30" | b"XB30") {
            for row in dst.chunks_mut(stride).take(rows) {
                for pixel in row[..width].as_chunks_mut::<4>().0 {
                    let word = u32::from_le_bytes(*pixel);
                    let (red, blue) = (word & 0x3ff, word >> 20 & 0x3ff);
                    *pixel = (word & 0xc00f_fc00 | red << 20 | blue).to_le_bytes();
                }
            }

            return;
        }

        if !matches!(&self.format, b"AB24" | b"XB24") {
            return;
        }

        for row in dst.chunks_mut(stride).take(rows) {
            for pixel in row[..width].as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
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

        let (max_w, max_h) = self.import_limit(index);
        let surface = &mut self.surfaces[index];
        let w = image.width.min(max_w);
        let h = image.height.min(max_h);
        let alpha = image.alpha();
        let ten_bit = image.ten_bit();
        let old_image = (
            surface.image_w,
            surface.image_h,
            surface.alpha,
            surface.ten_bit,
        );
        let new_image = !surface.mapped || old_image != (w, h, alpha, ten_bit);
        surface.alpha = alpha;
        surface.ten_bit = ten_bit;
        surface.image_w = w;
        surface.image_h = h;

        let retain_pixels = std::mem::take(&mut surface.dma.retain_pixels);

        let sampled = !retain && crate::gpu::dmabuf::sampled(&mut self.render.gpu, surface, buffer);

        if old_image != (surface.image_w, surface.image_h, alpha, ten_bit)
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
                .add(Rect::new(0, 0, surface.image_w, surface.image_h));
        }

        let replaced = surface
            .held
            .as_ref()
            .is_none_or(|old| old.buffer() != buffer);

        if replaced && surface.damage.is_empty() {
            self.dirty.add(output);
        }

        surface.held = DirectPresent::from_dmabuf(buffer);
        surface.hdr = None;
    }
}
