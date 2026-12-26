/// Where a chroma sample sits along one axis, relative to the luma sample
/// pair it covers (luma samples 2j and 2j+1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromaOffset {
    /// On the first luma sample (left or top, "cosited").
    Start,
    /// Halfway between the pair.
    Middle,
    /// On the second luma sample (bottom).
    End,
}

impl ChromaOffset {
    /// Offset in quarter luma samples.
    fn quarters(self) -> i32 {
        match self {
            Self::Start => 0,
            Self::Middle => 2,
            Self::End => 4,
        }
    }
}

/// Chroma sample position of a subsampled image (H.273 `Chroma420SampleLocType`).
/// The default is type 0, left-cosited and vertically centered, the usual video siting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChromaSiting {
    pub x: ChromaOffset,
    pub y: ChromaOffset,
}

impl Default for ChromaSiting {
    fn default() -> Self {
        Self::new(ChromaOffset::Start, ChromaOffset::Middle)
    }
}

impl ChromaSiting {
    pub fn new(x: ChromaOffset, y: ChromaOffset) -> Self {
        Self { x, y }
    }

    /// Chroma sample pair and blend weight for luma coordinate `luma` on the x axis.
    pub(super) fn horizontal(self, luma: usize, count: usize) -> Blend {
        Blend::at(luma, self.x.quarters(), count)
    }

    /// Chroma row pair and blend weight for luma row `luma`.
    pub(super) fn vertical(self, luma: usize, count: usize) -> Blend {
        Blend::at(luma, self.y.quarters(), count)
    }
}

/// Linear interpolation between chroma samples `low` and `high`:
/// `(low * (8 - high_weight) + high * high_weight + 4) / 8`.
#[derive(Clone, Copy)]
pub(super) struct Blend {
    pub low: usize,
    pub high: usize,
    pub high_weight: u32,
}

impl Blend {
    /// Chroma samples sit at luma `2j + offset / 4`; a luma sample at `p` lies at
    /// chroma coordinate `(4p - offset) / 8` eighths of a chroma sample.
    fn at(luma: usize, offset_quarters: i32, count: usize) -> Self {
        let eighths = 4 * luma as i128 - i128::from(offset_quarters);
        let low = eighths.div_euclid(8);
        let high_weight = eighths.rem_euclid(8) as u32;
        let last = count as i128 - 1;

        Self {
            low: low.clamp(0, last) as usize,
            high: (low + 1).clamp(0, last) as usize,
            high_weight,
        }
    }
}
