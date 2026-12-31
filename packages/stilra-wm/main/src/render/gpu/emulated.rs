//! Headless stand-in for a pair of KMS dumb buffers (`Fixture::dumb_buffers`): each
//! mirrored frame is copied into the next buffer by that buffer's own damage, the way
//! `Session::draw` copies into its dumb buffers. Holds the renderer's other in-process
//! switch too, so product code never calls into `testing/`.
use crate::gpu::DumbTarget;
use crate::render::Damage;

/// While set, HDR frames include the pointer, as `WM_TEST_FRAMES_CURSOR` does for a
/// session (a plane-less output: the light pass draws it).
pub(crate) static FRAMES_CURSOR: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// Set while a case presents through emulated dumb buffers.
    pub(crate) static BUFFERS: std::cell::RefCell<Option<Buffers>> =
        const { std::cell::RefCell::new(None) };
}

/// Whether frames are mirrored into emulated dumb buffers.
pub(crate) fn active() -> bool {
    BUFFERS.with_borrow(Option::is_some)
}

/// Row padding past the frame width, so the copy must honour the pitch.
const PADDING: usize = 64;

pub(crate) struct Buffers {
    bytes: [Vec<u8>; 2],
    damage: [Damage; 2],
    pitch: usize,
    width: usize,
    next: usize,
    /// Pixels copied into the last presented buffer.
    pub(crate) copied: u64,
    /// Real time the last copy took (mirror to buffer).
    pub(crate) copy_time: std::time::Duration,
}

impl Buffers {
    pub(crate) fn new(w: i32, h: i32) -> Self {
        let pitch = w as usize * 4 + PADDING;
        let full = || {
            let mut damage = Damage::new(w, h);
            damage.add(wm_core::layout::Rect::new(0, 0, w, h));
            damage
        };

        Self {
            bytes: [vec![0; pitch * h as usize], vec![0; pitch * h as usize]],
            damage: [full(), full()],
            pitch,
            width: w as usize,
            next: 0,
            copied: 0,
            copy_time: std::time::Duration::ZERO,
        }
    }

    /// Copies the frame's `damage` (and what this buffer missed) from the mirror.
    pub(crate) fn present(
        &mut self,
        gpu: &crate::gpu::Renderer,
        damage: &[wm_core::layout::Rect],
    ) -> std::io::Result<()> {
        for buffer in &mut self.damage {
            for &rect in damage {
                buffer.add(rect);
            }
        }

        let index = self.next;
        let mut target = DumbTarget {
            bytes: &mut self.bytes[index],
            pitch: self.pitch,
            ten_bit: false,
        };

        let start = std::time::Instant::now();
        self.copied = gpu
            .core
            .copy_mirror(&mut target, self.damage[index].iter())?;
        self.copy_time = start.elapsed();
        self.damage[index].clear();
        self.next ^= 1;

        Ok(())
    }

    /// The last presented buffer as tightly packed BGRA rows.
    pub(crate) fn shown(&self) -> Vec<u8> {
        let bytes = &self.bytes[self.next ^ 1];

        bytes
            .chunks_exact(self.pitch)
            .flat_map(|row| &row[..self.width * 4])
            .copied()
            .collect()
    }
}
