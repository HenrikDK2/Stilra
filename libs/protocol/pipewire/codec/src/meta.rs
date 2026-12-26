//! SPA metadata values shared by node and transport code.

/// `struct spa_point`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// `struct spa_region`: position and size in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    /// `spa_meta_region_is_valid`: both dimensions non-zero.
    pub fn is_valid(&self) -> bool {
        self.width != 0 && self.height != 0
    }

    /// Bounding region with extents saturated to the SPA range.
    ///
    /// ```text
    /// use stilra_pipewire_codec::meta::Region;
    ///
    /// let first = Region { x: -1, y: 0, width: 2, height: 2 };
    /// let second = Region { x: 2, ..first };
    /// assert_eq!(first.union(second), Region { width: 5, ..first });
    /// ```
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (i64::from(self.x) + i64::from(self.width))
            .max(i64::from(other.x) + i64::from(other.width));
        let bottom = (i64::from(self.y) + i64::from(self.height))
            .max(i64::from(other.y) + i64::from(other.height));

        Self {
            x,
            y,
            width: u32::try_from(right - i64::from(x)).unwrap_or(u32::MAX),
            height: u32::try_from(bottom - i64::from(y)).unwrap_or(u32::MAX),
        }
    }
}

/// `struct spa_meta_header`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeaderMeta {
    /// `SPA_META_HEADER_FLAG_*`, e.g. [`crate::abi::meta::HEADER_FLAG_CORRUPTED`].
    pub flags: u32,
    pub offset: u32,
    /// Presentation time in ns.
    pub pts: i64,
    pub dts_offset: i64,
    /// Frame sequence number.
    pub seq: u64,
}

/// `struct spa_chunk`: where valid data lies in a buffer data plane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chunk {
    pub offset: u32,
    /// Valid bytes; 0 for a metadata-only frame.
    pub size: u32,
    pub stride: i32,
    /// `SPA_CHUNK_FLAG_*`.
    pub flags: i32,
}
