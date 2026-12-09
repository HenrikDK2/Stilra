//! Surface and buffer dimensions.

/// Width and height in pixels.
///
/// ```text
/// use stilra_wlclient::Size;
///
/// let logical = Size::new(1280, 720);
///
/// assert_eq!(logical.scaled(2), Size::new(2560, 1440));
/// assert_eq!(logical.area(), 921_600);
/// assert!(!logical.is_empty());
/// assert!(Size::default().is_empty());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// True when either side is zero, as in a configure that leaves the size to the client.
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Pixel count.
    pub const fn area(self) -> usize {
        self.width as usize * self.height as usize
    }

    /// Both sides multiplied by an integer buffer scale, saturating.
    pub const fn scaled(self, scale: u32) -> Self {
        Self {
            width: self.width.saturating_mul(scale),
            height: self.height.saturating_mul(scale),
        }
    }
}
