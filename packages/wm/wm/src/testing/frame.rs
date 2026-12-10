//! The presented frame as 8-bit pixels, copied from memory (no file, no encode).

use crate::State;

/// One output frame, `width * height` pixels in BGRA byte order.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
}

impl Frame {
    /// `[r, g, b]` at `(x, y)`.
    pub fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        assert!(
            x < self.width && y < self.height,
            "pixel ({x}, {y}) outside frame"
        );
        let at = (y * self.width + x) * 4;
        let [b, g, r, _] = self.bgra[at..at + 4] else {
            unreachable!()
        };
        [r, g, b]
    }
}

/// Reads the latest composed frame the way `backend::headless::dump` does for an
/// untransformed SDR output (GPU readback, else the CPU frame); panics on HDR or a
/// rotated output, which no case reads yet.
pub(super) fn read(s: &mut State) -> Frame {
    assert!(s.output_color.is_none(), "HDR frames are not read yet");
    assert!(
        s.outputs
            .iter()
            .all(|output| output.transform == stilra_scale::Transform::Normal),
        "rotated frames are not read yet"
    );
    let (width, height) = (s.w as usize, s.h as usize);
    let bgra = s
        .dump_gpu()
        .expect("read back the GPU frame")
        .unwrap_or_else(|| s.shown_frame().to_vec());
    assert_eq!(bgra.len(), width * height * 4, "frame size");

    Frame {
        width,
        height,
        bgra,
    }
}
