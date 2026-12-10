//! The presented frame as 8-bit pixels, copied from memory (no file, no encode).

use crate::State;

/// One output frame, `width * height` pixels in BGRA byte order.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}

impl Frame {
    /// `[red, green, blue]` at `(column, row)`.
    pub fn rgb(&self, column: usize, row: usize) -> [u8; 3] {
        assert!(
            column < self.width && row < self.height,
            "pixel ({column}, {row}) outside frame"
        );
        let at = (row * self.width + column) * 4;
        let [blue, green, red, _] = self.bgra[at..at + 4] else {
            unreachable!()
        };

        [red, green, blue]
    }
}

/// Reads the latest composed frame the way `backend::headless::dump` does for an
/// untransformed SDR output (a directly presented client buffer, else GPU readback, else
/// the CPU frame); panics on HDR or a
/// rotated output, which no case reads yet.
pub(super) fn read(state: &mut State) -> Frame {
    assert!(
        state.render.output_color.is_none(),
        "HDR frames are not read yet"
    );
    assert!(
        state
            .outputs
            .iter()
            .all(|output| output.transform == stilra_scale::Transform::Normal),
        "rotated frames are not read yet"
    );
    let (width, height) = (state.w as usize, state.h as usize);

    let bgra = match direct(state, width, height) {
        Some(bgra) => bgra,
        None => state
            .dump_gpu()
            .expect("read back the GPU frame")
            .unwrap_or_else(|| state.shown_frame().to_vec()),
    };

    assert_eq!(bgra.len(), width * height * 4, "frame size");

    Frame {
        width,
        height,
        bgra,
    }
}

/// The client buffer a direct present shows (a fullscreen surface such as the lock screen
/// skips composition), copied as `backend::headless::dump` does; `None` when composed.
fn direct(state: &mut State, width: usize, height: usize) -> Option<Vec<u8>> {
    let frame = state.presented.clone()?;
    assert!(!frame.ten_bit(), "10-bit direct frames are not read yet");

    if frame.is_gpu() {
        return Some(state.read_lease(frame.buffer()).unwrap_or_default());
    }

    let row = width * 4;
    let mut bgra = vec![0; row * height];
    let source = frame.source()?;

    for (y, line) in bgra.chunks_exact_mut(row).enumerate() {
        assert!(
            source.copy_rows((0, y), line, row, row, 1),
            "read the directly presented buffer"
        );
    }

    Some(bgra)
}
