//! The Y'CbCr to R'G'B' conversion a surface asks for: matrix, range and chroma
//! siting from its color representation, with video defaults when unset. The
//! CPU decoder and the Vulkan sampler conversion read the same key.
use super::super::Image;
use crate::{
    handlers::color_representation::{ChromaLocation, Coefficients, Range, SurfaceRepresentation},
    state::{State, Surface},
};

use wayland_server::Resource;

use stilra_color::{ChromaOffset, ChromaSiting, YCbCrCoefficients, YCbCrRange, YuvFormat};
use stilra_sys_vulkan::vk::{ChromaSite, Ycbcr, YcbcrModel};

/// Largest height decoded with BT.601 when the client set no matrix; taller
/// buffers are assumed to be HD video (BT.709).
const SD_MAX_HEIGHT: i32 = 719;

/// What a decode or sampler conversion is built for; a change redraws the
/// whole surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    pub format: YuvFormat,
    pub coefficients: Coefficients,
    pub range: Range,
    pub location: Option<ChromaLocation>,
}

impl Image {
    /// The conversion of this Y'CbCr buffer under the representation the last
    /// commit applied; `None` for packed RGB.
    pub(crate) fn current_key(&self, surface: &Surface) -> Option<Key> {
        let representation = surface
            .hints
            .representation
            .as_ref()
            .map(|state| state.current());

        self.key(representation)
    }

    /// Like `current_key`, under the representation the next commit applies.
    pub(crate) fn next_key(&self, surface: &Surface) -> Option<Key> {
        let representation = surface
            .hints
            .representation
            .as_ref()
            .map(|state| state.next());

        self.key(representation)
    }

    fn key(&self, representation: Option<SurfaceRepresentation>) -> Option<Key> {
        let yuv = self.yuv.as_ref()?;
        let representation = representation.unwrap_or_default();

        Some(Key::of(representation, yuv.format, self.height))
    }
}

impl Key {
    /// The conversion `representation` applies to a `format` buffer `height` rows tall.
    fn of(representation: SurfaceRepresentation, format: YuvFormat, height: i32) -> Self {
        let (coefficients, range) = resolve(representation, height);

        Self {
            format,
            coefficients,
            range,
            location: representation.chroma_location,
        }
    }

    pub(super) fn coefficients(self) -> YCbCrCoefficients {
        match self.coefficients {
            Coefficients::Bt601 => YCbCrCoefficients::Bt601,
            Coefficients::Bt2020 => YCbCrCoefficients::Bt2020,
            _ => YCbCrCoefficients::Bt709,
        }
    }

    pub(super) fn range(self) -> YCbCrRange {
        match self.range {
            Range::Limited => YCbCrRange::Limited,
            _ => YCbCrRange::Full,
        }
    }

    /// H.273 `Chroma420SampleLocType` 0..=5; unset keeps the video default (type 0).
    pub(crate) fn siting(self) -> ChromaSiting {
        use ChromaOffset::{End, Middle, Start};

        match self.location {
            Some(ChromaLocation::Type1) => ChromaSiting::new(Middle, Middle),
            Some(ChromaLocation::Type2) => ChromaSiting::new(Start, Start),
            Some(ChromaLocation::Type3) => ChromaSiting::new(Middle, Start),
            Some(ChromaLocation::Type4) => ChromaSiting::new(Start, End),
            Some(ChromaLocation::Type5) => ChromaSiting::new(Middle, End),
            _ => ChromaSiting::default(),
        }
    }

    /// The Vulkan sampler conversion. Vulkan sites chroma on the even sample
    /// or midway; bottom-sited chroma (types 4 and 5) samples midway.
    pub(crate) fn vulkan(self) -> Ycbcr {
        let model = match self.coefficients {
            Coefficients::Bt601 => YcbcrModel::Bt601,
            Coefficients::Bt2020 => YcbcrModel::Bt2020,
            _ => YcbcrModel::Bt709,
        };

        let site = |offset: ChromaOffset| match offset {
            ChromaOffset::Start | ChromaOffset::End => ChromaSite::CositedEven,
            ChromaOffset::Middle => ChromaSite::Midpoint,
        };

        let siting = self.siting();

        Ycbcr {
            model,
            full_range: self.range != Range::Limited,
            x_site: site(siting.x),
            y_site: site(siting.y),
        }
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

impl State {
    /// A commit changed the color representation without attaching a buffer:
    /// shows the current Y'CbCr buffer with the new conversion. The renderer
    /// imports it again, mapped buffers decode again, and GPU buffers the
    /// renderer does not sample are copied again (`State::import_lease`).
    pub(crate) fn reconvert_yuv(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];

        // Scanned-out buffers convert on the plane (`render::planes`).
        if surface.held.is_some() {
            return;
        }

        let Some(buffer) = surface.dma.current.clone() else {
            return;
        };

        let Some(image) = buffer.data::<Image>().filter(|image| image.yuv.is_some()) else {
            return;
        };

        if let Some(rect) = surface.rect {
            self.dirty.add(rect);
        }

        if crate::gpu::dmabuf::sampled(&mut self.render.gpu, surface, &buffer) {
            return;
        }

        if image.map.is_some() {
            let (w, h) = (surface.image.w, surface.image.h);
            image.import(surface, w, h, false);
            return;
        }

        self.import_lease(index, &buffer);
    }
}
