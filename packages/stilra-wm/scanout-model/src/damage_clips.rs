//! `FB_DAMAGE_CLIPS` for the primary plane: the rectangles this flip changed against
//! the framebuffer on screen. Drivers that copy the framebuffer (virtio, USB
//! DisplayLink, some panel self refresh) then move only those rectangles.
use stilra_sys_display::drm;
use wm_core_api::layout::Rect;

/// More rectangles than this are not worth a blob; the flip goes without clips.
const MAX_RECTS: usize = 64;

/// `struct drm_mode_rect`: x1, y1, x2, y2.
const RECT_BYTES: usize = 16;

/// Which framebuffer source produced the primary plane's damage clips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipSource {
    Dumb,
    Gpu,
    Direct,
}

#[derive(Default)]
pub struct Clips {
    /// `FB_DAMAGE_CLIPS` of the primary plane, looked up once (`None`: unsupported).
    prop: Option<drm::ScalarProperty>,
    looked_up: bool,
    /// Blob of the current request, destroyed once it was committed.
    blob: Option<u32>,
    /// The reused request carries a nonzero value that must be reset.
    armed: bool,
    /// This frame's partial damage, reused across frames to avoid per-frame allocations.
    frame: Vec<Rect>,
    /// Source of `frame` for this flip (`None` when unrecorded).
    frame_source: Option<ClipSource>,
    /// Source of the last landed flip; switching source forces a full-frame update.
    last_landed: Option<ClipSource>,
}

/// Frees `blob`; a failure only leaks it, so it is reported and the flip goes on.
fn destroy(card: &drm::Card, blob: u32) {
    if let Err(error) = card.destroy_blob(blob) {
        stilra_log::warn!("kms", "destroy damage clip blob {blob}: {error}");
    }
}

/// The wire bytes of `rects`, or `None` when clips would not help: no rectangle,
/// too many, or one covering `bounds`.
fn encode(rects: &[Rect], bounds: Rect) -> Option<Vec<u8>> {
    let covers = |r: &Rect| {
        r.x <= bounds.x
            && r.y <= bounds.y
            && r.x + r.w >= bounds.x + bounds.w
            && r.y + r.h >= bounds.y + bounds.h
    };

    if rects.is_empty() || rects.len() > MAX_RECTS || rects.iter().any(covers) {
        return None;
    }

    let mut bytes = Vec::with_capacity(rects.len() * RECT_BYTES);

    for r in rects {
        for value in [r.x, r.y, r.x + r.w, r.y + r.h] {
            bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }

    Some(bytes)
}

impl Clips {
    /// A new frame starts: nothing is known about its damage yet.
    #[inline]
    pub fn begin(&mut self) {
        self.frame.clear();
        self.frame_source = None;
    }

    /// Mutable scratch buffer for paths (GPU targets) that collect damage before clearing `dirty`.
    #[inline]
    pub fn scratch(&mut self) -> &mut Vec<Rect> {
        self.frame.clear();
        self.frame_source = None;
        &mut self.frame
    }

    /// Marks damage written into `scratch()` as this frame's clips from `source`.
    #[inline]
    pub fn commit_scratch(&mut self, source: ClipSource) {
        self.frame_source = Some(source);
    }

    /// Records the primary plane's damage for this frame (dumb, GPU target, or direct scanout).
    #[inline]
    pub fn record(&mut self, source: ClipSource, damage: impl Iterator<Item = Rect>) {
        self.frame.clear();
        self.frame.extend(damage);
        self.frame_source = Some(source);
    }

    /// Sets the plane's clips in `request`, or resets them for a frame without.
    pub fn attach(
        &mut self,
        card: &drm::Card,
        (plane, bounds): (u32, Rect),
        request: &mut drm::AtomicRequest,
        modeset: bool,
    ) -> std::io::Result<()> {
        // opt-switch: owner=lead since=2026-12-17 hw-only
        if !stilra_sys::opt!("kms-damage-clips") {
            return Ok(());
        }

        // A frame that returned before its commit left its blob behind.
        if let Some(stale) = self.blob.take() {
            destroy(card, stale);
        }

        if !self.looked_up {
            self.looked_up = true;
            self.prop = card
                .properties(plane, drm::PLANE)?
                .get("FB_DAMAGE_CLIPS")
                .and_then(|property| card.scalar_property(property.id).ok());
        }

        let Some(prop) = self.prop.take() else {
            return Ok(());
        };

        let result = self.attach_with(
            bounds,
            modeset,
            |bytes| card.create_blob(bytes).ok(),
            |value| request.set(plane, &prop, value),
        );
        self.prop = Some(prop);
        result
    }

    fn attach_with(
        &mut self,
        bounds: Rect,
        modeset: bool,
        create_blob: impl FnOnce(&[u8]) -> Option<u32>,
        set: impl FnOnce(u64) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        if modeset {
            // Modeset commits a fresh `initial` request, not the reused `self.flip`.
            // Leave `self.armed` untouched so the next non-modeset flip still resets
            // any destroyed blob ID left in `self.flip`.
            return Ok(());
        }

        let same_source = self.frame_source.is_some() && self.frame_source == self.last_landed;
        let blob = same_source
            .then_some(self.frame.as_slice())
            .and_then(|rects| encode(rects, bounds))
            .and_then(|bytes| create_blob(&bytes));

        if blob.is_none() && !self.armed {
            return Ok(());
        }

        self.blob = blob;
        set(blob.map_or(0, u64::from))?;
        self.armed = blob.is_some();

        if blob.is_some() {
            stilra_sys::opt_active!("kms-damage-clips");
        }

        Ok(())
    }

    /// The request was committed or refused: free its blob and remember which
    /// primary-plane source now backs the screen.
    pub fn committed(&mut self, card: &drm::Card, landed: bool) {
        self.committed_with(landed, |blob| {
            destroy(card, blob);
        });
    }

    fn committed_with(&mut self, landed: bool, destroy_blob: impl FnOnce(u32)) {
        if let Some(blob) = self.blob.take() {
            destroy_blob(blob);
        }

        self.last_landed = if landed { self.frame_source } else { None };
    }

    /// Drops cached property and flip state when `Session::install` replaces `self.flip`.
    pub fn reset(&mut self, card: &drm::Card) {
        if let Some(blob) = self.blob.take() {
            destroy(card, blob);
        }

        self.prop = None;
        self.looked_up = false;
        self.armed = false;
        self.frame.clear();
        self.frame_source = None;
        self.last_landed = None;
    }
}

#[cfg(test)]
mod tests;
