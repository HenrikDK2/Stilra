//! GPU scanout targets: the Vulkan renderer composes straight into exported images that
//! KMS shows as primary plane framebuffers.
//!
//! Format and modifiers come from the primary plane (`IN_FORMATS`), intersected with
//! what Vulkan exports for color attachments. Two images rotate per output (one on
//! screen, one queued or rendering); a third grows only when a frame found both busy
//! and is freed after a quiet period (`scanout-double-buffer`; otherwise three always). A frame repaints the damage of
//! every frame since its image was last rendered (buffer age). The plane waits on the
//! render sync_file through `IN_FENCE_FD`; the CPU never waits on the GPU.
use super::scanout::Device;
use crate::planes::Format;
use wm_core_api::damage::Damage;

use std::io;
use stilra_sys_vulkan_api::vk::ScanoutImage;
use wm_core_api::layout::Rect;

/// Most images per output.
pub const SWAPCHAIN: usize = 3;

/// Images kept in steady state with `scanout-double-buffer`.
pub const STEADY: usize = 2;

/// Frames without a busy image before a grown third image is freed.
const QUIET_FRAMES: u32 = 1200;

/// Images allocated up front.
pub fn initial() -> usize {
    // opt-switch: owner=lead since=2026-12-16
    stilra_sys::opt_pick!("scanout-double-buffer", STEADY, SWAPCHAIN)
}

/// Composed frame formats, preferred first. The renderer writes opaque pixels, so the
/// alpha format only serves planes without XR24.
const CANDIDATES: [[u8; 4]; 2] = [*b"XR24", *b"AR24"];

/// The target format and the plane modifiers allowed for it; `None` modifiers allow
/// every modifier the renderer exports (fake planes with `--planes tiled`).
pub fn negotiate(primary: &[Format], any_modifier: bool, hdr: bool) -> Option<([u8; 4], Vec<u64>)> {
    let candidates: &[[u8; 4]] = if hdr { &[*b"XR30"] } else { &CANDIDATES };
    candidates.iter().find_map(|fourcc| {
        let modifiers: Vec<u64> = primary
            .iter()
            .filter(|format| format.fourcc == *fourcc)
            .map(|format| format.modifier)
            .collect();

        if modifiers.is_empty() {
            None
        } else if any_modifier {
            Some((*fourcc, Vec::new()))
        } else {
            Some((*fourcc, modifiers))
        }
    })
}

/// Where a swapchain image is in its cycle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Use {
    Free,
    /// Rendered and in the request being built or committed.
    Rendered,
    /// Committed; on screen once the flip completes.
    Queued,
    Shown,
}

struct Target {
    fb: u32,
    modifier: u64,
    /// Output damage since this image was last rendered.
    stale: Damage,
    usage: Use,
}

pub struct GpuTargets {
    fourcc: [u8; 4],
    targets: Vec<Target>,
    /// The image the next frame renders into after `last`.
    last: usize,
    /// A commit happened since the last flip event.
    flip_pending: bool,
    /// Frames since an image was last missing (grown) or the chain last grew.
    quiet: u32,
    pub size: Rect,
}

impl GpuTargets {
    /// Imports `images` as framebuffers of `fourcc` on `device`. A failed import frees
    /// the framebuffers made so far.
    pub fn new(
        device: &mut dyn Device,
        images: &[ScanoutImage],
        fourcc: [u8; 4],
    ) -> io::Result<Self> {
        let first = images
            .first()
            .ok_or_else(|| io::Error::other("no images"))?;
        let size = Rect::new(0, 0, first.width as i32, first.height as i32);
        let mut targets = Vec::with_capacity(images.len());

        for image in images {
            match device.add_target(image, fourcc) {
                Ok(fb) => targets.push(Target {
                    fb,
                    modifier: image.modifier,
                    stale: Self::full(size),
                    usage: Use::Free,
                }),
                Err(error) => {
                    for target in &targets {
                        device.remove_fb(target.fb);
                    }

                    return Err(error);
                }
            }
        }

        Ok(Self {
            fourcc,
            targets,
            last: images.len() - 1,
            flip_pending: false,
            quiet: 0,
            size,
        })
    }

    fn full(size: Rect) -> Damage {
        let mut damage = Damage::new(size.w, size.h);
        damage.add(size);

        damage
    }

    /// Picks the next free image, round robin, for this frame.
    pub fn acquire(&mut self) -> Option<usize> {
        let count = self.targets.len();

        (1..=count)
            .map(|step| (self.last + step) % count)
            .find(|&index| self.targets[index].usage == Use::Free)
    }

    /// Imports one more image after `acquire` found every image busy.
    pub fn grow(
        &mut self,
        device: &mut dyn Device,
        image: &ScanoutImage,
        fourcc: [u8; 4],
    ) -> io::Result<()> {
        let fb = device.add_target(image, fourcc)?;

        self.targets.push(Target {
            fb,
            modifier: image.modifier,
            stale: Self::full(self.size),
            usage: Use::Free,
        });
        self.quiet = 0;

        Ok(())
    }

    /// Counts a frame that found a free image; after a quiet period frees the last image
    /// beyond `STEADY` when idle and returns its framebuffer to retire.
    pub fn settle(&mut self, shrink: impl FnOnce(usize) -> bool) -> Option<u32> {
        if self.targets.len() <= STEADY || self.flip_pending {
            return None;
        }

        self.quiet = self.quiet.saturating_add(1);
        let last = self.targets.len() - 1;

        if self.quiet < QUIET_FRAMES || self.last == last || self.targets[last].usage != Use::Free {
            return None;
        }

        if !shrink(last) {
            return None;
        }

        self.quiet = 0;
        self.targets.pop().map(|target| target.fb)
    }

    /// Damage the frame rendering into `index` must repaint besides its own.
    pub fn stale(&self, index: usize) -> impl Iterator<Item = Rect> + '_ {
        self.targets[index].stale.iter()
    }

    /// Swapchain images.
    pub fn count(&self) -> usize {
        self.targets.len()
    }

    /// No image misses any change: a frame would repaint nothing.
    pub fn clean(&self) -> bool {
        self.targets.iter().all(|target| target.stale.is_empty())
    }

    /// The currently shown image misses no scene change: a cursor-only commit can
    /// reuse the displayed primary framebuffer without composing into another image.
    pub fn shown_clean(&self) -> bool {
        !self.flip_pending
            && self
                .targets
                .iter()
                .any(|target| target.usage == Use::Shown && target.stale.is_empty())
    }

    /// Other images miss the changes in this scene, independent of buffer age.
    pub fn damage_others(&mut self, index: usize, dirty: impl Iterator<Item = Rect> + Clone) {
        for (other, target) in self.targets.iter_mut().enumerate() {
            if other != index {
                for rect in dirty.clone() {
                    target.stale.add(rect);
                }
            }
        }
    }

    pub fn rendered(&mut self, index: usize) {
        let target = &mut self.targets[index];
        target.stale.clear();
        target.usage = Use::Rendered;

        self.last = index;
    }

    pub fn fb(&self, index: usize) -> u32 {
        self.targets[index].fb
    }

    pub fn format(&self, index: usize) -> Format {
        Format {
            fourcc: self.fourcc,
            modifier: self.targets[index].modifier,
        }
    }

    /// A rendered image not shown this frame (a client buffer took the primary plane).
    pub fn unused(&mut self, index: usize) {
        if self.targets[index].usage == Use::Rendered {
            self.targets[index].usage = Use::Free;
        }
    }

    /// A request was committed, with or without a rendered image.
    pub fn committed(&mut self) {
        for target in &mut self.targets {
            if target.usage == Use::Rendered {
                target.usage = Use::Queued;
            }
        }

        self.flip_pending = true;
    }

    /// The committed request reached the screen: the image it replaced is free, also
    /// when a client buffer or the dumb buffer replaced it.
    pub fn flipped(&mut self) {
        if !std::mem::take(&mut self.flip_pending) {
            return;
        }

        for target in &mut self.targets {
            target.usage = match target.usage {
                Use::Queued => Use::Shown,
                Use::Shown => Use::Free,
                usage => usage,
            };
        }
    }

    /// Every framebuffer, to free once no request shows them.
    pub fn fbs(&self) -> impl Iterator<Item = u32> + '_ {
        self.targets.iter().map(|target| target.fb)
    }

    /// One trace line: format, modifier and image count.
    pub fn describe(&self) -> String {
        let fourcc = String::from_utf8_lossy(&self.fourcc);
        let modifier = self.targets.first().map_or(0, |target| target.modifier);

        format!(
            "kms-gpu-targets {fourcc}:{modifier:#x} {}",
            self.targets.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanout::FakeDevice;

    fn test_image() -> ScanoutImage {
        ScanoutImage {
            fd: stilra_sys::memory::anonymous_file().unwrap().into(),
            width: 64,
            height: 32,
            modifier: 0,
            planes: vec![(0, 64 * 4)],
        }
    }

    fn damage_rect() -> Damage {
        let mut damage = Damage::new(64, 32);
        damage.add(Rect::new(0, 0, 16, 16));
        damage
    }

    #[test]
    fn shown_clean_allows_cursor_flip_when_backbuffer_is_stale() {
        let mut device: FakeDevice = "default".parse().unwrap();
        let images = [test_image(), test_image()];
        let mut targets = GpuTargets::new(&mut device, &images, *b"XR24").unwrap();
        assert!(!targets.shown_clean());

        let first = targets.acquire().unwrap();
        targets.damage_others(first, damage_rect().iter());
        targets.rendered(first);
        assert!(!targets.shown_clean(), "not yet committed or shown");

        targets.committed();
        assert!(!targets.shown_clean(), "flip still pending");

        targets.flipped();
        assert!(!targets.clean(), "backbuffer must still carry stale damage");
        assert!(
            targets.shown_clean(),
            "shown image is clean so cursor-only flip may reuse it"
        );
    }

    #[test]
    fn shown_clean_rejects_dirtied_shown_image_and_client_replacement() {
        let mut device: FakeDevice = "default".parse().unwrap();
        let images = [test_image(), test_image()];
        let mut targets = GpuTargets::new(&mut device, &images, *b"XR24").unwrap();

        let first = targets.acquire().unwrap();
        targets.rendered(first);
        targets.committed();
        targets.flipped();
        assert!(targets.shown_clean());

        // Rendering a new frame dirties the currently shown image; cancelling keeps it stale.
        let second = targets.acquire().unwrap();
        targets.damage_others(second, damage_rect().iter());
        targets.rendered(second);
        targets.unused(second);
        assert!(!targets.shown_clean());

        // A clean frame restores shown_clean, then a client primary commit clears Shown.
        let third = targets.acquire().unwrap();
        targets.rendered(third);
        targets.committed();
        targets.flipped();
        assert!(targets.shown_clean());

        targets.committed();
        targets.flipped();
        assert!(!targets.shown_clean());
    }
}
