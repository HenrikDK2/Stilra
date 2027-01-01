use super::Image;
use crate::dmabuf::lease::trace_import;
use crate::dmabuf::{half::DmabufHalfSurfaceOps as _, yuv::DmabufYuvSurfaceOps as _};
use crate::scaled::ScaledStateOps as _;
use wm_commit::color::ColorSurfaceOps as _;
use wm_commit_model::direct::DirectPresent;
use wm_state::{State, Surface};
use wm_trace_model::Event;

use std::{io, os::fd::AsFd};
use stilra_sys_dmabuf::dmabuf::{Access, sync_end, sync_start};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::dmabuf::host_copy::Retained;
use wm_core_api::layout::Rect;

fn profile_readback(image: &Image, surface: u32) -> Option<stilra_trace::profile::Span> {
    stilra_trace::profile::span!(
        "surface-readback",
        [
            surface.into(),
            u32::from_le_bytes(image.format).into(),
            image.modifier,
            u64::from(image.map.is_none())
        ]
    )
}

fn warn_copy(image: &Image, surface: u32, reason: &str) {
    stilra_log::warn!(
        "dmabuf",
        surface = surface,
        format = image.format,
        modifier = image.modifier,
        planes = image.metadata.len() + 1,
        "dma-buf copy failed: {reason}"
    );
}

/// `Surface` operations of this module.
pub trait DmabufImportSurfaceOps {
    /// Shows `image`, `w` by `h` pixels of it, through the CPU path; `new_image` replaces
    /// every pixel. False when client memory is unreadable.
    fn import(&mut self, image: &Image, w: i32, h: i32, new_image: bool) -> bool;

    /// Copies the damaged pixels of `image` into the surface's own; `new` replaces them
    /// all. False when client memory is unreadable.
    fn import_cpu(&mut self, image: &Image, w: i32, h: i32, new: bool) -> bool;
}

impl DmabufImportSurfaceOps for Surface {
    fn import(&mut self, image: &Image, w: i32, h: i32, new_image: bool) -> bool {
        if image.half_float() {
            return self.import_placeholder((w, h));
        }

        self.import_cpu(image, w, h, new_image)
    }

    fn import_cpu(&mut self, image: &Image, w: i32, h: i32, new: bool) -> bool {
        let copy = self.dma.active_copy.take();
        let readback = copy.as_ref().map_or(Ok(None), |copy| {
            copy.pixels()
                .map(|pixels| pixels.map(|pixels| (pixels, copy.stride())))
        });
        let imported = self.import_cpu_readback(image, (w, h), new, copy.is_some(), readback);
        self.dma.active_copy = copy;
        imported
    }
}

pub trait DmabufImportSurfaceLocal {
    fn import_cpu_readback(
        &mut self,
        image: &Image,
        size: (i32, i32),
        new: bool,
        attempted: bool,
        readback: io::Result<Option<(&[u8], usize)>>,
    ) -> bool;

    fn import_cpu_pixels(
        &mut self,
        image: &Image,
        _: (i32, i32),
        new: bool,
        copied: Option<(&[u8], usize)>,
    ) -> bool;
}

impl DmabufImportSurfaceLocal for Surface {
    fn import_cpu_readback(
        &mut self,
        image: &Image,
        size: (i32, i32),
        new: bool,
        attempted: bool,
        readback: io::Result<Option<(&[u8], usize)>>,
    ) -> bool {
        let copied = readback
            .inspect_err(|error| warn_copy(image, self.id, &error.to_string()))
            .ok()
            .flatten();
        let imported = self.import_cpu_pixels(image, size, new, copied);
        // Missing compositor readback is recoverable. Only a client mapping that
        // could not be read takes the protocol-error path.
        if attempted && imported && copied.is_none() {
            self.dma.request_recovery();
        }
        imported
    }

    fn import_cpu_pixels(
        &mut self,
        image: &Image,
        (w, h): (i32, i32),
        new: bool,
        copied: Option<(&[u8], usize)>,
    ) -> bool {
        let stride = w as usize * 4;

        image.resize_pixels(
            &mut self.image.pixels,
            stride * h as usize,
            new && copied.is_some(),
        );
        let _readback = copied.and_then(|_| profile_readback(image, self.id));
        let fallback = image.map.is_none() && copied.is_none();
        let recovered = self.dma.fallback.replace(fallback);

        if fallback && !recovered {
            warn_copy(image, self.id, "no readable mapping or completed host copy");
        }

        if new || fallback || recovered {
            self.damage.clear();
            self.damage.add(Rect::new(0, 0, w, h));
        }

        self.image
            .solid_rows
            .resize(if self.image.alpha { h as usize } else { 0 }, None);

        // Y'CbCr without a mapping or a host copy shows the placeholder below.
        if image.yuv.is_some() && !fallback {
            return self.import_yuv(image, (w, h), copied.map(|(pixels, _)| pixels));
        }

        if image.map.is_some() && sync_start(image.fd.as_fd(), Access::Read).is_err() {
            return false;
        }

        let mut ok = true;

        for rect in self.damage.iter() {
            let rect = rect.clip(Rect::new(0, 0, w, h));

            if rect.w == 0 || rect.h == 0 {
                continue;
            }

            let retained = Retained {
                pixels: &mut self.image.pixels,
                solid_rows: &mut self.image.solid_rows,
                stride,
                ten_bit: self.image.ten_bit,
            };
            ok &= image.copy_rect(retained, rect, copied);
        }

        if image.map.is_some() {
            ok &= sync_end(image.fd.as_fd(), Access::Read).is_ok()
        }

        ok
    }
}

/// `State` operations of this module.
pub trait DmabufImportStateOps {
    /// `retain` keeps the buffer as a direct-present lease instead of copying its pixels.
    fn import_dma(&mut self, index: usize, buffer: &WlBuffer, retain: bool) -> bool;
}

impl DmabufImportStateOps for State {
    fn import_dma(&mut self, index: usize, buffer: &WlBuffer, retain: bool) -> bool {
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

        let sampled =
            !retain && wm_commit_intake::sampled::sampled(&mut self.render.gpu, surface, buffer);

        if old_image != (surface.image.w, surface.image.h, alpha, ten_bit)
            && let Some(rect) = surface.rect
        {
            self.dirty.add(rect);
        }

        if retain {
            wm_commit_intake::sampled::stop_sampling(&mut self.render.gpu, surface.id);
            self.hold_dma(index, buffer, new_image);
        } else if sampled {
            surface.dma.replace_placeholder(false);

            if *surface.current_color() != stilra_color::ColorDescription::default() {
                self.trace
                    .push(Event::Number("dmabuf-gpu-color", surface.id.into()));
            }
        } else if !retain_pixels {
            if !surface.import(image, w, h, new_image) {
                warn_copy(image, surface.id, "buffer or synchronization is unreadable");
                surface.obj.post_error(0u32, "unreadable dma-buffer");
                return false;
            }

            trace_import(&mut self.trace, surface.id);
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
}

trait DmabufImportStateLocal {
    /// Lease a direct-present candidate instead of copying it; readers copy only when
    /// they need pixels (`Surface::restore_direct`, dumps, window capture).
    fn hold_dma(&mut self, index: usize, buffer: &WlBuffer, new_image: bool);
}

impl DmabufImportStateLocal for State {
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
