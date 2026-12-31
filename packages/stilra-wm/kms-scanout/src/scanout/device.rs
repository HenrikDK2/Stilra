//! The device side of scanout: framebuffer import and TEST_ONLY validation, on a real
//! DRM card or on the fake behind `--kms-fake`.
use super::{
    caps::KmsPlane,
    request::{Assignment, Prop},
};

use crate::planes::{Format, PlaneModel, Slot, SpecError, parse_fourcc};
use stilra_log::StallGuard;

use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use stilra_sys_display::drm;
use stilra_sys_vulkan_api::vk::ScanoutImage;

/// A driver call slower than one 60 Hz frame is logged.
const STALL_MS: u64 = 16;

/// A client dma-buf to import as a framebuffer: size, DRM fourcc, modifier and up to
/// four memory planes (fd, offset, stride), first plane first.
pub struct FbSource<'a> {
    pub width: u32,
    pub height: u32,
    pub format: [u8; 4],
    pub modifier: u64,
    pub planes: [Option<(BorrowedFd<'a>, u32, u32)>; 4],
}

impl FbSource<'_> {
    fn memory_planes(&self) -> impl Iterator<Item = (BorrowedFd<'_>, u32, u32)> + '_ {
        self.planes.iter().map_while(|plane| *plane)
    }
}

pub trait Device {
    /// Imports a client dma-buf as a framebuffer and returns its id.
    fn add_fb(&mut self, image: &FbSource<'_>) -> io::Result<u32>;

    /// Imports a renderer swapchain image as a `fourcc` framebuffer and returns its id.
    fn add_target(&mut self, image: &ScanoutImage, fourcc: [u8; 4]) -> io::Result<u32>;

    fn remove_fb(&mut self, fb: u32);

    /// Validates `request` against the current device state without applying it.
    fn test(&mut self, request: &[Assignment]) -> io::Result<()>;
}

/// A DRM card whose plane properties were validated once at startup.
pub struct CardDevice {
    card: drm::Card,
    properties: Vec<(u32, Prop, drm::ScalarProperty)>,
}

impl CardDevice {
    pub fn new(card: &drm::Card, planes: &[KmsPlane]) -> io::Result<Self> {
        let mut properties = Vec::new();

        for plane in planes {
            let known = card.properties(plane.id, drm::PLANE)?;

            for prop in Prop::ALL {
                if let Some(property) = known.get(prop.name()) {
                    properties.push((plane.id, prop, card.scalar_property(property.id)?));
                }
            }
        }

        Ok(Self {
            card: card.clone(),
            properties,
        })
    }

    /// Copies `request` into `out`, the request the backend commits.
    #[inline]
    pub fn apply(&self, request: &[Assignment], out: &mut drm::AtomicRequest) -> io::Result<()> {
        for assignment in request {
            // perf-ok: small bounded `properties`; linear scan beats building an index
            let property = self
                // perf-ok: small bounded `properties`; linear scan beats building an index
                .properties
                .iter()
                .find(|(plane, prop, _)| *plane == assignment.plane && *prop == assignment.prop);

            if let Some((_, _, property)) = property {
                out.set(assignment.plane, property, assignment.value)?;
            }
        }

        Ok(())
    }
}

impl Device for CardDevice {
    fn add_fb(&mut self, image: &FbSource<'_>) -> io::Result<u32> {
        let _stall = StallGuard::start("kms", "add-fb", STALL_MS);
        let mut framebuffer = drm::Framebuffer {
            width: image.width,
            height: image.height,
            pixel_format: u32::from_le_bytes(image.format),
            ..Default::default()
        };

        // The framebuffer keeps its own reference; the GEM handles close after AddFB2.
        let mut handles = Vec::with_capacity(4);

        for (index, (fd, offset, stride)) in image.memory_planes().enumerate() {
            let handle = self.card.import_dmabuf(fd)?;
            framebuffer.handles[index] = handle.id();
            framebuffer.offsets[index] = offset;
            framebuffer.pitches[index] = stride;
            framebuffer.modifier[index] = image.modifier;
            handles.push(handle);
        }

        self.card.add_fb2_modifiers(framebuffer)
    }

    fn add_target(&mut self, image: &ScanoutImage, fourcc: [u8; 4]) -> io::Result<u32> {
        let _stall = StallGuard::start("kms", "add-target", STALL_MS);
        let mut framebuffer = drm::Framebuffer {
            width: image.width,
            height: image.height,
            pixel_format: u32::from_le_bytes(fourcc),
            ..Default::default()
        };

        // Every memory plane lives in the one exported allocation.
        let handle = self.card.import_dmabuf(image.fd.as_fd())?;

        for (index, (offset, pitch)) in image.planes.iter().take(4).enumerate() {
            framebuffer.handles[index] = handle.id();
            framebuffer.offsets[index] = *offset;
            framebuffer.pitches[index] = *pitch;
            framebuffer.modifier[index] = image.modifier;
        }

        self.card.add_fb2_modifiers(framebuffer)
    }

    fn remove_fb(&mut self, fb: u32) {
        if let Err(error) = self.card.remove_fb(fb) {
            stilra_log::warn!("kms", "remove framebuffer {fb}: {error}");
        }
    }

    fn test(&mut self, request: &[Assignment]) -> io::Result<()> {
        let _stall = StallGuard::start("kms", "test-only", STALL_MS);
        let mut atomic = self.card.atomic_request();
        self.apply(request, &mut atomic)?;

        atomic.commit(drm::TEST_ONLY, 0)
    }
}

/// Plane ids of the fake device: the primary is 31, overlays follow, the cursor is 40.
pub fn fake_planes(model: &PlaneModel) -> Vec<KmsPlane> {
    let plane = |id, slot| KmsPlane {
        id,
        slot,
        fence: true,
    };

    let mut planes = vec![plane(31, Slot::Primary)];

    for index in 0..model.overlays.len() {
        planes.push(plane(32 + index as u32, Slot::Overlay(index as u8)));
    }

    if model.cursor.is_some() {
        planes.push(plane(40, Slot::Cursor));
    }

    planes
}

/// A device that imports everything except `noimport` formats and refuses `reject`
/// (plane, format) pairs at test time.
///
/// Spec: comma-separated `reject=PLANE:FOURCC[:MODIFIER]` and `noimport=FOURCC`, where
/// PLANE is `primary`, `overlayN` or `cursor` and MODIFIER defaults to LINEAR.
#[derive(Default)]
pub struct FakeDevice {
    pub clock: bool,
    reject: Vec<(Slot, Format)>,
    noimport: Vec<[u8; 4]>,
    planes: Vec<KmsPlane>,
    framebuffers: Vec<(u32, Format)>,
    next_fb: u32,
}

fn parse_slot(name: &str) -> Result<Slot, SpecError> {
    match name {
        "primary" => Ok(Slot::Primary),
        "cursor" => Ok(Slot::Cursor),
        _ => name
            .strip_prefix("overlay")
            .and_then(|index| index.parse().ok())
            .map(Slot::Overlay)
            .ok_or_else(|| SpecError::Plane(name.to_owned())),
    }
}

impl std::str::FromStr for FakeDevice {
    type Err = SpecError;

    fn from_str(spec: &str) -> Result<Self, SpecError> {
        let mut device = Self {
            next_fb: 1,
            ..Self::default()
        };

        for key in spec
            .split(',')
            .filter(|key| !key.is_empty() && *key != "default")
        {
            if key == "clock" {
                device.clock = true;
                continue;
            }

            match key.split_once('=') {
                Some(("reject", value)) => {
                    let mut fields = value.split(':');
                    let slot = parse_slot(fields.next().unwrap_or_default())?;
                    let fourcc = parse_fourcc(fields.next().unwrap_or_default())?;
                    let modifier = fields.next().map_or(Ok(0), |text| {
                        u64::from_str_radix(text.trim_start_matches("0x"), 16)
                            .map_err(|_| SpecError::Modifier(text.to_owned()))
                    })?;

                    device.reject.push((slot, Format { fourcc, modifier }));
                }
                Some(("noimport", fourcc)) => device.noimport.push(parse_fourcc(fourcc)?),
                _ => return Err(SpecError::FakeKey(key.to_owned())),
            }
        }

        Ok(device)
    }
}

impl FakeDevice {
    pub fn set_planes(&mut self, planes: &[KmsPlane]) {
        self.planes = planes.to_vec();
    }
}

impl Device for FakeDevice {
    fn add_fb(&mut self, image: &FbSource<'_>) -> io::Result<u32> {
        if self.noimport.contains(&image.format) {
            return Err(io::Error::other("AddFB2 refused"));
        }

        let fb = self.next_fb;
        self.next_fb += 1;

        let format = Format {
            fourcc: image.format,
            modifier: image.modifier,
        };

        self.framebuffers.push((fb, format));

        Ok(fb)
    }

    fn add_target(&mut self, image: &ScanoutImage, fourcc: [u8; 4]) -> io::Result<u32> {
        if self.noimport.contains(&fourcc) {
            return Err(io::Error::other("AddFB2 refused"));
        }

        let fb = self.next_fb;
        self.next_fb += 1;

        let format = Format {
            fourcc,
            modifier: image.modifier,
        };

        self.framebuffers.push((fb, format));

        Ok(fb)
    }

    fn remove_fb(&mut self, fb: u32) {
        self.framebuffers.retain(|(id, _)| *id != fb);
    }

    fn test(&mut self, request: &[Assignment]) -> io::Result<()> {
        for assignment in request {
            if assignment.prop != Prop::FbId {
                continue;
            }

            // perf-ok: small bounded `framebuffers`; linear scan beats building an index
            let format = self
                // perf-ok: small bounded `framebuffers`; linear scan beats building an index
                .framebuffers
                .iter()
                .find(|(fb, _)| u64::from(*fb) == assignment.value)
                .map(|(_, format)| *format);
            let slot = self
                .planes
                .iter()
                .find(|plane| plane.id == assignment.plane)
                .map(|plane| plane.slot);

            if let (Some(format), Some(slot)) = (format, slot)
                // perf-ok: small bounded `reject`; linear scan beats building an index
                && self.reject.contains(&(slot, format))
            {
                return Err(io::Error::other("TEST_ONLY refused"));
            }
        }

        Ok(())
    }
}
