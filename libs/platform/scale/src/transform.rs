/// An orthogonal transform from native buffer coordinates to display coordinates.
/// Values match the Wayland output transform enum.
///
/// ```text
/// use stilra_scale::Transform;
///
/// assert_eq!(Transform::Rotate90.size((1920, 1080)), (1080, 1920));
/// assert_eq!(Transform::Rotate90.point((3, 5), (1919, 1079)), (5, 1916));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Transform {
    #[default]
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    Flipped,
    Flipped90,
    Flipped180,
    Flipped270,
}

impl Transform {
    const VALUES: [Self; 8] = [
        Self::Normal,
        Self::Rotate90,
        Self::Rotate180,
        Self::Rotate270,
        Self::Flipped,
        Self::Flipped90,
        Self::Flipped180,
        Self::Flipped270,
    ];
    const LABELS: [&str; 8] = [
        "normal",
        "90",
        "180",
        "270",
        "flipped",
        "flipped-90",
        "flipped-180",
        "flipped-270",
    ];

    pub fn parse(label: &str) -> Option<Self> {
        Self::LABELS
            .iter()
            .position(|name| *name == label)
            .map(|index| Self::VALUES[index])
    }

    pub const fn label(self) -> &'static str {
        Self::LABELS[self as usize]
    }

    pub const fn inverse(self) -> Self {
        match self {
            Self::Rotate90 => Self::Rotate270,
            Self::Rotate270 => Self::Rotate90,
            other => other,
        }
    }

    pub fn size<T>(self, (width, height): (T, T)) -> (T, T) {
        if self as u32 & 1 == 0 {
            (width, height)
        } else {
            (height, width)
        }
    }

    /// Maps a point in a rectangle. Use the full extent for edge coordinates,
    /// the size less one for pixel indices, or zero for motion vectors.
    pub fn point<T: std::ops::Sub<Output = T>>(
        self,
        (x, y): (T, T),
        (right, bottom): (T, T),
    ) -> (T, T) {
        match self {
            Self::Normal => (x, y),
            Self::Rotate90 => (y, right - x),
            Self::Rotate180 => (right - x, bottom - y),
            Self::Rotate270 => (bottom - y, x),
            Self::Flipped => (right - x, y),
            Self::Flipped90 => (y, x),
            Self::Flipped180 => (x, bottom - y),
            Self::Flipped270 => (bottom - y, right - x),
        }
    }
}
