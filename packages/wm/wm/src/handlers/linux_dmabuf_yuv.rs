//! Y'CbCr dma-bufs decoded on the CPU into the surface's RGB pixels.
//!
//! Only system-memory (udmabuf) buffers qualify; GPU buffers need the renderer's
//! sampler conversion. The decode applies the surface's color representation:
//! matrix, range and chroma location. It copies the damaged rows of each plane
//! into reusable scratch, then runs the integer decoder from `stilra-color`.
use super::{Image, parameters::Plane, params::Error};
use crate::{
    handlers::color_representation::{ChromaLocation, Coefficients, Range, SurfaceRepresentation},
    state::Surface,
};

use std::os::fd::AsFd;
use stilra_color::{
    ChromaOffset, ChromaSiting, YCbCrCoefficients, YCbCrRange, YuvDecoder, YuvFormat, YuvImage,
};

use stilra_sys::{
    dmabuf::{self, Access, sync_end, sync_start},
    memory::Mapping,
};

use wm_core::layout::Rect;

/// Largest height decoded with BT.601 when the client set no matrix; taller
/// buffers are assumed to be HD video (BT.709).
const SD_MAX_HEIGHT: i32 = 719;

/// Mappings of the chroma planes (the luma plane uses `Image::map`).
pub(crate) struct Yuv {
    pub format: YuvFormat,
    chroma: Vec<Mapping>,
}

impl Yuv {
    /// `planes` are the memory planes after the first. `None` when a plane cannot
    /// be mapped for the CPU.
    pub(super) fn new(
        format: YuvFormat,
        width: i32,
        height: i32,
        planes: &[Plane],
    ) -> Result<Option<Self>, Error> {
        let mut chroma = Vec::new();

        for (plane, memory) in planes.iter().zip(1..) {
            let row = format.row_bytes(memory, width as usize);
            let rows = format.plane_rows(memory, height as usize);

            if plane.modifier == 0 && (plane.stride as usize) < row {
                return Err(Error::OutOfBounds);
            }

            let end = plane.offset as usize + plane.stride as usize * rows;

            match dmabuf::map_system_memory(plane.fd.as_fd(), end) {
                Ok(mapping) => chroma.push(mapping),
                Err(_) => return Ok(None),
            }
        }

        Ok(Some(Self { format, chroma }))
    }
}

/// What the decoder was built for; a change redraws the whole surface.
type Key = (YuvFormat, Coefficients, Range, Option<ChromaLocation>);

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

        let (format, coefficients, range, location) = key;
        let decoder = YuvDecoder::new(
            format,
            coefficients_of(coefficients),
            range_of(range),
            siting_of(location),
        );
        self.decoder = Some((key, decoder));

        true
    }
}

/// Matrix and range for a buffer; unset (identity) guesses limited-range video.
fn resolve(representation: SurfaceRepresentation, height: i32) -> (Coefficients, Range) {
    if representation.coefficients != Coefficients::Identity {
        return (representation.coefficients, representation.range);
    }

    let matrix = if height <= SD_MAX_HEIGHT {
        Coefficients::Bt601
    } else {
        Coefficients::Bt709
    };

    (matrix, Range::Limited)
}

fn coefficients_of(coefficients: Coefficients) -> YCbCrCoefficients {
    match coefficients {
        Coefficients::Bt601 => YCbCrCoefficients::Bt601,
        Coefficients::Bt2020 => YCbCrCoefficients::Bt2020,
        _ => YCbCrCoefficients::Bt709,
    }
}

fn range_of(range: Range) -> YCbCrRange {
    match range {
        Range::Limited => YCbCrRange::Limited,
        _ => YCbCrRange::Full,
    }
}

/// H.273 `Chroma420SampleLocType` 0..=5; unset keeps the video default (type 0).
fn siting_of(location: Option<ChromaLocation>) -> ChromaSiting {
    use ChromaOffset::{End, Middle, Start};

    match location {
        Some(ChromaLocation::Type1) => ChromaSiting::new(Middle, Middle),
        Some(ChromaLocation::Type2) => ChromaSiting::new(Start, Start),
        Some(ChromaLocation::Type3) => ChromaSiting::new(Middle, Start),
        Some(ChromaLocation::Type4) => ChromaSiting::new(Start, End),
        Some(ChromaLocation::Type5) => ChromaSiting::new(Middle, End),
        _ => ChromaSiting::default(),
    }
}

impl Image {
    /// Decodes the damaged rows of a Y'CbCr buffer into `surface.pixels`
    /// (`w` pixels per row, cropped from the buffer). A new representation
    /// damages the whole surface. False when client memory is unreadable.
    pub(super) fn import_yuv(&self, yuv: &Yuv, surface: &mut Surface, w: i32, h: i32) -> bool {
        let representation = surface
            .representation
            .as_ref()
            .map_or_else(SurfaceRepresentation::default, |state| state.current());
        let (coefficients, range) = resolve(representation, self.height);
        let key = (
            yuv.format,
            coefficients,
            range,
            representation.chroma_location,
        );

        let decoding = surface.dma.yuv.get_or_insert_default();

        if decoding.prepare(key) {
            surface.damage.clear();
            surface.damage.add(Rect::new(0, 0, w, h));
        }

        let mut ok = true;

        for (fd, _, _) in self.memory_planes() {
            ok &= sync_start(fd, Access::Read).is_ok();
        }

        if ok {
            let bounds = Rect::new(0, 0, w, h);

            for rect in surface.damage.iter() {
                let rect = rect.clip(bounds);

                if rect.w == 0 || rect.h == 0 {
                    continue;
                }

                let rows = rect.y as usize..(rect.y + rect.h) as usize;
                ok &= self.decode_rows(yuv, decoding, rows, &mut surface.pixels, w as usize);
            }
        }

        for (fd, _, _) in self.memory_planes() {
            ok &= sync_end(fd, Access::Read).is_ok();
        }

        ok
    }

    /// Copies the plane rows a decode of `rows` reads, then decodes them.
    fn decode_rows(
        &self,
        yuv: &Yuv,
        decoding: &mut Decoding,
        rows: std::ops::Range<usize>,
        pixels: &mut [u8],
        out_width: usize,
    ) -> bool {
        let format = yuv.format;
        let (width, height) = (self.width as usize, self.height as usize);
        let Some((_, decoder)) = decoding.decoder.as_mut() else {
            return false;
        };

        let layout = std::iter::once((self.offset, self.stride)).chain(
            self.metadata
                .iter()
                .map(|plane| (plane.offset as usize, plane.stride as usize)),
        );

        for (index, (offset, stride)) in layout.enumerate() {
            let needed = decoder.source_rows(format, index, rows.clone(), height);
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

        let [luma, first, second] = &decoding.planes;
        let image = YuvImage::new(format, width, height, [luma, first, second]);
        decoding.row.resize(width, [0; 4]);

        for y in rows {
            let target = &mut pixels[y * out_width * 4..(y + 1) * out_width * 4];
            let target = target.as_chunks_mut::<4>().0;

            if out_width == width {
                decoder.decode(&image, y..y + 1, target);
            } else {
                decoder.decode(&image, y..y + 1, &mut decoding.row);
                target.copy_from_slice(&decoding.row[..out_width]);
            }
        }

        true
    }
}
