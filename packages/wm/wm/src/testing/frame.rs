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
/// untransformed SDR output (GPU readback, else the CPU frame); panics on HDR or a
/// rotated output, which no case reads yet.
pub(super) fn read(state: &mut State) -> Frame {
    assert!(state.output_color.is_none(), "HDR frames are not read yet");
    assert!(
        state
            .outputs
            .iter()
            .all(|output| output.transform == stilra_scale::Transform::Normal),
        "rotated frames are not read yet"
    );
    let (width, height) = (state.w as usize, state.h as usize);
    let bgra = state
        .dump_gpu()
        .expect("read back the GPU frame")
        .unwrap_or_else(|| state.shown_frame().to_vec());
    assert_eq!(bgra.len(), width * height * 4, "frame size");

    Frame {
        width,
        height,
        bgra,
    }
}
