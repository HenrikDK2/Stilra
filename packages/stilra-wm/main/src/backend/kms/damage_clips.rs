//! `FB_DAMAGE_CLIPS` for the primary plane: the rectangles this flip changed against
//! the framebuffer on screen. Drivers that copy the framebuffer (virtio, USB
//! DisplayLink, some panel self refresh) then move only those rectangles.
use stilra_sys_display::drm;
use wm_core::layout::Rect;

/// More rectangles than this are not worth a blob; the flip goes without clips.
const MAX_RECTS: usize = 64;

/// `struct drm_mode_rect`: x1, y1, x2, y2.
const RECT_BYTES: usize = 16;

#[derive(Default)]
pub(super) struct Clips {
    /// `FB_DAMAGE_CLIPS` of the primary plane, looked up once (`None`: unsupported).
    prop: Option<drm::ScalarProperty>,
    looked_up: bool,
    /// Blob of the current request, destroyed once it was committed.
    blob: Option<u32>,
    /// The reused request carries a nonzero value that must be reset.
    armed: bool,
    /// This frame's partial damage, reused across frames to avoid per-frame allocations.
    frame: Vec<Rect>,
    /// Whether `frame` holds recorded damage for this frame.
    has_frame: bool,
    /// The previous frame landed with recorded damage, so the screen shows it entirely.
    steady: bool,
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
    pub(super) fn begin(&mut self) {
        self.frame.clear();
        self.has_frame = false;
    }

    /// Mutable scratch buffer for paths (GPU targets) that collect damage before clearing `dirty`.
    pub(super) fn scratch(&mut self) -> &mut Vec<Rect> {
        self.frame.clear();
        self.has_frame = false;
        &mut self.frame
    }

    /// Marks damage written into `scratch()` as this frame's clips.
    pub(super) fn commit_scratch(&mut self) {
        self.has_frame = true;
    }

    /// Records the primary plane's damage for this frame (dumb, GPU target, or direct scanout).
    pub(super) fn record(&mut self, damage: impl Iterator<Item = Rect>) {
        self.frame.clear();
        self.frame.extend(damage);
        self.has_frame = true;
    }

    /// Sets the plane's clips in `request`, or resets them for a frame without.
    pub(super) fn attach(
        &mut self,
        card: &drm::Card,
        (plane, bounds): (u32, Rect),
        request: &mut drm::AtomicRequest,
        modeset: bool,
    ) -> std::io::Result<()> {
        // opt-switch: owner=lead since=2026-12-17
        if !stilra_sys::opt!("kms-damage-clips") {
            return Ok(());
        }

        // A frame that returned before its commit left its blob behind.
        if let Some(stale) = self.blob.take() {
            let _ = card.destroy_blob(stale);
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

        let blob = self
            .has_frame
            .then_some(self.frame.as_slice())
            .filter(|_| self.steady)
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

    /// The request was committed or refused: free its blob and remember whether the
    /// screen now shows this frame's recorded buffer.
    pub(super) fn committed(&mut self, card: &drm::Card, landed: bool) {
        self.committed_with(landed, |blob| {
            let _ = card.destroy_blob(blob);
        });
    }

    fn committed_with(&mut self, landed: bool, destroy_blob: impl FnOnce(u32)) {
        if let Some(blob) = self.blob.take() {
            destroy_blob(blob);
        }

        self.steady = landed && self.has_frame;
    }

    /// Drops cached property and flip state when `Session::install` replaces `self.flip`.
    pub(super) fn reset(&mut self, card: &drm::Card) {
        if let Some(blob) = self.blob.take() {
            let _ = card.destroy_blob(blob);
        }

        self.prop = None;
        self.looked_up = false;
        self.armed = false;
        self.frame.clear();
        self.has_frame = false;
        self.steady = false;
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    fn word(bytes: &[u8], index: usize) -> i32 {
        i32::from_ne_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap())
    }

    #[stilra_unit::test]
    fn partial_damage_encodes_corner_pairs() {
        let bounds = Rect::new(0, 0, 100, 50);
        let bytes = encode(&[Rect::new(10, 5, 20, 8)], bounds).unwrap();

        assert_eq!(bytes.len(), RECT_BYTES);
        assert_eq!([0, 1, 2, 3].map(|i| word(&bytes, i)), [10, 5, 30, 13]);
    }

    #[stilra_unit::test]
    fn full_empty_and_many_rects_send_no_clips() {
        let bounds = Rect::new(0, 0, 100, 50);

        assert!(encode(&[], bounds).is_none());
        assert!(encode(&[bounds], bounds).is_none());
        assert!(encode(&[Rect::new(-5, -5, 200, 100)], bounds).is_none());

        let many = vec![Rect::new(0, 0, 1, 1); MAX_RECTS + 1];
        assert!(encode(&many, bounds).is_none());
    }

    #[stilra_unit::test]
    fn modeset_does_not_disarm_reused_flip_damage_clips() {
        let bounds = Rect::new(0, 0, 100, 50);
        let mut clips = Clips {
            steady: true,
            ..Default::default()
        };
        let mut flip_sets = Vec::new();
        let mut destroyed = Vec::new();

        // Frame 1: arm a damage-clip blob in the reused `self.flip` request.
        clips.begin();
        clips.record([Rect::new(10, 5, 20, 8)].into_iter());
        clips
            .attach_with(
                bounds,
                false,
                |_| Some(42),
                |value| {
                    flip_sets.push(value);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(flip_sets, [42]);
        assert!(clips.armed);
        clips.committed_with(true, |blob| destroyed.push(blob));
        assert_eq!(destroyed, [42]);

        // Frame 2: modeset commits `initial`, not `self.flip`; `self.armed` must stay true.
        clips.begin();
        clips
            .attach_with(
                bounds,
                true,
                |_| panic!("modeset must not create damage clips"),
                |_| panic!("modeset must not clear flip armed state"),
            )
            .unwrap();
        assert!(clips.armed);
        clips.committed_with(true, |_| {});

        // Frame 3: next normal flip with no clips must reset `self.flip` to 0.
        clips.begin();
        clips
            .attach_with(
                bounds,
                false,
                |_| None,
                |value| {
                    flip_sets.push(value);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(flip_sets, [42, 0]);
        assert!(!clips.armed);
    }

    #[stilra_unit::test]
    fn failed_attach_set_preserves_armed_and_retains_blob_for_cleanup() {
        let bounds = Rect::new(0, 0, 100, 50);
        let mut clips = Clips {
            steady: true,
            ..Default::default()
        };
        clips.begin();
        clips.record([Rect::new(10, 5, 20, 8)].into_iter());
        let err = clips
            .attach_with(
                bounds,
                false,
                |_| Some(77),
                |_| Err(std::io::Error::other("set failed")),
            )
            .unwrap_err();
        assert_eq!(err.to_string(), "set failed");
        assert!(!clips.armed);
        assert_eq!(clips.blob, Some(77));

        let mut destroyed = Vec::new();
        clips.committed_with(false, |blob| destroyed.push(blob));
        assert_eq!(destroyed, [77]);
    }

    #[stilra_unit::test]
    fn scratch_damage_arms_clips_on_steady_gpu_frames() {
        let bounds = Rect::new(0, 0, 100, 50);
        let mut clips = Clips {
            steady: true,
            ..Default::default()
        };
        clips.begin();
        clips.scratch().push(Rect::new(4, 4, 16, 16));
        clips.commit_scratch();
        let mut set_to = None;
        clips
            .attach_with(
                bounds,
                false,
                |_| Some(99),
                |value| {
                    set_to = Some(value);
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(set_to, Some(99));
        assert!(clips.armed);
    }
}
