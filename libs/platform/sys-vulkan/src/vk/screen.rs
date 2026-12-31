//! The output-sized images of one monitor.
//!
//! One canvas serves several monitors in turn: textures, effects and the command slot are
//! shared, the images a monitor shows are its own. Callers use one coordinate system for
//! the whole desktop; [`Canvas::local`] translates to pixels of the current images.
use super::canvas::validate_extent;
use super::ffi::{BufferImageCopy, Extent2D, Offset3D};
use super::mirror::Mirror;
use super::output_stage::OutputStage;
use super::readback::Readback;
use super::{Area, Canvas, OutputTarget, layers::EffectImage};
use std::borrow::Cow;
use std::io::Result;
use stilra_sys_vulkan_device::lease::Lease;

#[cfg(test)]
mod tests;

/// The images of a monitor that is not being drawn.
pub struct Screen {
    /// First: it waits before the images drop.
    lease: Lease,
    /// Desktop coordinate of its top-left pixel.
    origin: (i32, i32),
    extent: Extent2D,
    target: Option<OutputTarget>,
    chain: Vec<Option<OutputTarget>>,
    pq_chain: Vec<OutputTarget>,
    current: usize,
    hdr: Option<OutputStage>,
    sdr: Option<EffectImage>,
    mirror: Mirror,
    capture: Readback,
}

impl Screen {
    /// Follows its monitor to another place on the desktop; the pixels stay as they are.
    pub fn move_to(&mut self, x: i32, y: i32) {
        self.origin = (x, y);
    }
}

impl Canvas {
    /// Images for the monitor that shows `area` of the desktop.
    pub fn new_screen(&self, area: Area) -> Result<Screen> {
        let extent = validate_extent(area.width, area.height)?;

        Ok(Screen {
            lease: self.lease.share(),
            origin: (area.x, area.y),
            extent,
            target: None,
            chain: Vec::new(),
            pq_chain: Vec::new(),
            current: 0,
            hdr: None,
            sdr: None,
            mirror: Mirror::default(),
            capture: Readback::default(),
        })
    }

    /// Exchanges the current images with those of `screen`. Call between frames; the last
    /// one may still run.
    pub fn swap_screen(&mut self, screen: &mut Screen) {
        use std::mem::swap;

        screen.lease.hold(&self.lease);
        swap(&mut self.origin, &mut screen.origin);
        swap(&mut self.extent, &mut screen.extent);
        swap(&mut self.target, &mut screen.target);
        swap(&mut self.chain, &mut screen.chain);
        swap(&mut self.pq_chain, &mut screen.pq_chain);
        swap(&mut self.current, &mut screen.current);
        swap(&mut self.hdr, &mut screen.hdr);
        swap(&mut self.sdr, &mut screen.sdr);
        swap(&mut self.mirror, &mut screen.mirror);
        swap(&mut self.capture, &mut screen.capture);
    }

    /// Frees the images of a monitor that is gone, once no frame uses them.
    pub fn drop_screen(&self, mut screen: Screen) -> Result<()> {
        screen.lease.settle(&self.lease);

        if let Err(error) = self.slot.wait() {
            self.slot.retire(Box::new(screen));
            return Err(error);
        }
        drop(screen);

        Ok(())
    }

    /// The part of the desktop the current images show.
    pub(super) fn visible(&self) -> Area {
        let extent = self.extent;

        Area {
            x: self.origin.0,
            y: self.origin.1,
            width: extent.width,
            height: extent.height,
        }
    }

    /// `area` of the desktop in pixels of the current images.
    pub(super) fn local(&self, area: Area) -> Area {
        Area {
            x: area.x - self.origin.0,
            y: area.y - self.origin.1,
            ..area
        }
    }

    /// Transfers from the desktop as transfers from the current images.
    pub(super) fn local_copies<'c>(
        &self,
        copies: &'c [BufferImageCopy],
    ) -> Cow<'c, [BufferImageCopy]> {
        if self.origin == (0, 0) {
            return Cow::Borrowed(copies);
        }

        let shifted = |copy: &BufferImageCopy| BufferImageCopy {
            image_offset: Offset3D {
                x: copy.image_offset.x - self.origin.0,
                y: copy.image_offset.y - self.origin.1,
                z: 0,
            },
            ..*copy
        };

        Cow::Owned(copies.iter().map(shifted).collect())
    }
}
