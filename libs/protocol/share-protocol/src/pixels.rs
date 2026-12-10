//! Pixels of a thumbnail, independent of any image library.

/// Straight-alpha 0xAARRGGBB pixels, row-major.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}
