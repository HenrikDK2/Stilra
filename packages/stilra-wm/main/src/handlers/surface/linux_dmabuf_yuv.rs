//! Y'CbCr dma-bufs decoded on the CPU into the surface's RGB pixels.
//!
//! System-memory (udmabuf) buffers are read through their mappings; GPU
//! buffers the renderer does not sample are read from the copier's host copy,
//! which holds every plane tightly packed. The decode applies the surface's
//! color representation (`conversion::Key`): matrix, range and chroma location.
use super::{Image, parameters::Plane, params::Error};
use crate::state::Surface;

use std::os::fd::AsFd;
use stilra_color::{YuvDecoder, YuvFormat, YuvImage};

use stilra_sys::memory::Mapping;
use stilra_sys_dmabuf::dmabuf::{self, Access, sync_end, sync_start};

use wm_core::layout::Rect;

#[path = "linux_dmabuf_yuv_conversion.rs"]
pub(crate) mod conversion;
use conversion::Key;

/// Format and, for system memory, mappings of the chroma planes (the luma
/// plane uses `Image::map`).
pub(crate) struct Yuv {
    pub format: YuvFormat,
    chroma: Vec<Mapping>,
}

fn chroma_fd_size(fd: std::os::fd::BorrowedFd<'_>) -> Result<u64, &'static str> {
    use std::io::{Seek, SeekFrom};
    let mut file = fd
        .try_clone_to_owned()
        .map(std::fs::File::from)
        .map_err(|_| "cannot query chroma dma-buf size")?;
    file.seek(SeekFrom::End(0))
        .map_err(|_| "cannot query chroma dma-buf size")
}

impl Yuv {
    /// `planes` are the memory planes after the first. Maps them when `mapped`;
    /// the second value is false when the planes stay unmapped (GPU memory).
    fn new(
        format: YuvFormat,
        (width, height): (i32, i32),
        planes: &[Plane],
        mapped: bool,
    ) -> Result<Result<(Self, bool), &'static str>, Error> {
        let mut ends = Vec::with_capacity(planes.len());

        for (plane, memory) in planes.iter().zip(1..) {
            let row = format.row_bytes(memory, width as usize);
            let rows = format.plane_rows(memory, height as usize);
            let span = u64::from(plane.stride)
                .checked_mul(rows as u64)
                .ok_or(Error::OutOfBounds)?;
            let end = u64::from(plane.offset)
                .checked_add(span)
                .ok_or(Error::OutOfBounds)?;

            if plane.modifier == 0 {
                if (plane.stride as usize) < row {
                    return Err(Error::OutOfBounds);
                }
                let size = match chroma_fd_size(plane.fd.as_fd()) {
                    Ok(size) => size,
                    Err(message) => return Ok(Err(message)),
                };
                if end > size {
                    return Err(Error::OutOfBounds);
                }
            }

            ends.push(end);
        }

        if !mapped {
            return Ok(Ok((Self::unmapped(format), false)));
        }

        let mut chroma = Vec::with_capacity(planes.len());
        for (plane, end) in planes.iter().zip(ends) {
            let length = usize::try_from(end).map_err(|_| Error::OutOfBounds)?;
            match dmabuf::map_system_memory(plane.fd.as_fd(), length) {
                Ok(mapping) => chroma.push(mapping),
                Err(_) => return Ok(Ok((Self::unmapped(format), false))),
            }
        }

        Ok(Ok((Self { format, chroma }, true)))
    }

    /// Like `new`, mapping the planes when `luma` maps the first one; drops
    /// that mapping when another plane cannot be mapped.
    pub(super) fn attach(
        format: YuvFormat,
        size: (i32, i32),
        planes: &[Plane],
        luma: &mut Option<Mapping>,
    ) -> Result<Result<Self, &'static str>, Error> {
        let (yuv, mapped) = match Self::new(format, size, planes, luma.is_some())? {
            Ok(pair) => pair,
            Err(message) => return Ok(Err(message)),
        };

        if !mapped {
            *luma = None;
        }

        Ok(Ok(yuv))
    }

    fn unmapped(format: YuvFormat) -> Self {
        Self {
            format,
            chroma: Vec::new(),
        }
    }
}

/// Per-surface decode scratch, kept between commits.
#[derive(Default)]
pub(crate) struct Decoding {
    planes: [Vec<u8>; 3],
    row: Vec<[u8; 4]>,
    decoder: Option<(Key, YuvDecoder)>,
}

impl Decoding {
    /// Rebuilds the decoder when the key changed; true when it did.
    fn prepare(&mut self, key: Key) -> bool {
        if self.decoder.as_ref().is_some_and(|(held, _)| *held == key) {
            return false;
        }

        let decoder = YuvDecoder::new(key.format, key.coefficients(), key.range(), key.siting());
        self.decoder = Some((key, decoder));

        true
    }
}

impl Image {
    /// Decodes the damaged rows of a Y'CbCr buffer into `surface.pixels`
    /// (`w` pixels per row, cropped from the buffer), from its mappings or
    /// from `copied`, the copier's host copy. A new representation damages
    /// the whole surface. False when client memory is unreadable.
    pub(super) fn import_yuv(
        &self,
        yuv: &Yuv,
        surface: &mut Surface,
        (w, h): (i32, i32),
        copied: Option<&[u8]>,
    ) -> bool {
        let Some(key) = self.current_key(surface) else {
            return false;
        };

        let _conversion =
            stilra_trace::profile::span!("surface-cpu-conversion", [surface.id.into(), 0, 0, 0]);
        let decoding = surface.dma.yuv.get_or_insert_default();

        if decoding.prepare(key) {
            surface.damage.clear();
            surface.damage.add(Rect::new(0, 0, w, h));
        }

        let bounds = Rect::new(0, 0, w, h);
        let damage = surface
            .damage
            .iter()
            .map(|rect| rect.clip(bounds))
            .filter(|rect| rect.w > 0 && rect.h > 0)
            .map(|rect| rect.y as usize..(rect.y + rect.h) as usize);

        if let Some(source) = copied.filter(|_| self.map.is_none()) {
            let Some(image) = self.host_image(yuv.format, source) else {
                return false;
            };

            for rows in damage {
                self.decode_image(decoding, &image, rows, &mut surface.pixels, w as usize);
            }

            return true;
        }

        let mut ok = true;

        for (fd, _, _) in self.memory_planes() {
            ok &= sync_start(fd, Access::Read).is_ok();
        }

        for rows in damage {
            ok = ok && self.decode_mapped(yuv, decoding, rows, &mut surface.pixels, w as usize);
        }

        for (fd, _, _) in self.memory_planes() {
            ok &= sync_end(fd, Access::Read).is_ok();
        }

        ok
    }

    /// Source rows behind surface `rows`: the same rows, or mirrored when the
    /// buffer is upside down.
    fn source_rows(&self, rows: &std::ops::Range<usize>) -> std::ops::Range<usize> {
        let height = self.height as usize;

        if self.inverted {
            height - rows.end..height - rows.start
        } else {
            rows.clone()
        }
    }

    /// The planes of the copier's host copy, which stores each plane tightly
    /// packed, one after another. `None` when the copy is too short.
    fn host_image<'a>(&self, format: YuvFormat, pixels: &'a [u8]) -> Option<YuvImage<'a>> {
        let (width, height) = (self.width as usize, self.height as usize);
        let mut planes: [&[u8]; 3] = [&[]; 3];
        let mut offset = 0;

        for (index, plane) in planes.iter_mut().enumerate().take(format.plane_count()) {
            let len = format.row_bytes(index, width) * format.plane_rows(index, height);

            *plane = pixels.get(offset..offset + len)?;
            offset += len;
        }

        Some(YuvImage::new(format, width, height, planes))
    }

    /// Copies the plane rows a decode of `rows` reads, then decodes them.
    fn decode_mapped(
        &self,
        yuv: &Yuv,
        decoding: &mut Decoding,
        rows: std::ops::Range<usize>,
        pixels: &mut [u8],
        out_width: usize,
    ) -> bool {
        let format = yuv.format;
        let (width, height) = (self.width as usize, self.height as usize);
        let source = self.source_rows(&rows);
        let Some((_, decoder)) = decoding.decoder.as_ref() else {
            return false;
        };

        let layout = std::iter::once((self.offset, self.stride)).chain(
            self.metadata
                .iter()
                .map(|plane| (plane.offset as usize, plane.stride as usize)),
        );

        for (index, (offset, stride)) in layout.enumerate() {
            let needed = decoder.source_rows(format, index, source.clone(), height);
            let row_bytes = format.row_bytes(index, width);
            let scratch = &mut decoding.planes[index];
            scratch.resize(row_bytes * format.plane_rows(index, height), 0);

            let map = if index == 0 {
                self.map.as_ref()
            } else {
                yuv.chroma.get(index - 1)
            };

            let Some(map) = map else {
                return false;
            };

            let copied = map.copy_rows(
                offset + stride * needed.start,
                stride,
                &mut scratch[needed.start * row_bytes..],
                row_bytes,
                row_bytes,
                needed.len(),
            );

            if !copied {
                return false;
            }
        }

        let planes = std::mem::take(&mut decoding.planes);
        let [luma, first, second] = &planes;
        let image = YuvImage::new(format, width, height, [luma, first, second]);
        self.decode_image(decoding, &image, rows, pixels, out_width);
        decoding.planes = planes;

        true
    }

    /// Decodes surface `rows` of `image` into `pixels`, `out_width` pixels per row.
    fn decode_image(
        &self,
        decoding: &mut Decoding,
        image: &YuvImage<'_>,
        rows: std::ops::Range<usize>,
        pixels: &mut [u8],
        out_width: usize,
    ) {
        let width = self.width as usize;
        let height = self.height as usize;
        let Some((_, decoder)) = decoding.decoder.as_mut() else {
            return;
        };

        decoding.row.resize(width, [0; 4]);

        for y in rows {
            let source = if self.inverted { height - 1 - y } else { y };
            let target = &mut pixels[y * out_width * 4..(y + 1) * out_width * 4];
            let target = target.as_chunks_mut::<4>().0;

            if out_width == width {
                decoder.decode(image, source..source + 1, target);
            } else {
                decoder.decode(image, source..source + 1, &mut decoding.row);
                target.copy_from_slice(&decoding.row[..out_width]);
            }
        }
    }
}
