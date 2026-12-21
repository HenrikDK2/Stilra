use std::fmt;

/// Straight-alpha 8-bit RGBA color.
///
/// ```text
/// use stilra_color::Rgba;
///
/// let accent = Rgba::parse_hex("#3584e4").unwrap();
/// assert_eq!(accent, Rgba::opaque(0x35, 0x84, 0xe4));
/// assert_eq!(accent.to_string(), "#3584e4");
///
/// let glass = Rgba::from_u32(0x10101080);
/// assert_eq!(glass.to_u32(), 0x10101080);
/// assert_eq!(glass.premultiplied_argb(), 0x80080808);
///
/// let middle = Rgba::BLACK.lerp(Rgba::opaque(200, 100, 0), 0.5);
/// assert_eq!(middle, Rgba::opaque(100, 50, 0));
/// ```
/// Default is fully transparent black.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgba {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl Rgba {
    pub const BLACK: Self = Self::opaque(0, 0, 0);
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);

    pub const fn new(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red,
            green,
            blue,
            alpha,
        }
    }

    pub const fn opaque(red: u8, green: u8, blue: u8) -> Self {
        Self::new(red, green, blue, 255)
    }

    /// Unpacks `0xRRGGBBAA`.
    pub const fn from_u32(rgba: u32) -> Self {
        Self::new(
            (rgba >> 24) as u8,
            (rgba >> 16) as u8,
            (rgba >> 8) as u8,
            rgba as u8,
        )
    }

    /// Packs into `0xRRGGBBAA`.
    pub const fn to_u32(self) -> u32 {
        (self.red as u32) << 24
            | (self.green as u32) << 16
            | (self.blue as u32) << 8
            | self.alpha as u32
    }

    /// Parses `#rgb`, `#rrggbb` or `#rrggbbaa`; the whole text must match.
    pub fn parse_hex(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;

        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }

        let value = u32::from_str_radix(digits, 16).ok()?;
        let expand = |nibble: u32| (nibble * 17) as u8;

        match digits.len() {
            3 => Some(Self::opaque(
                expand(value >> 8 & 15),
                expand(value >> 4 & 15),
                expand(value & 15),
            )),
            6 => Some(Self::from_u32(value << 8 | 255)),
            8 => Some(Self::from_u32(value)),
            _ => None,
        }
    }

    /// Like [`Self::parse_hex`] without the `#rgb` shorthand: `#rrggbb` or `#rrggbbaa`.
    pub fn parse_hex_full(text: &str) -> Option<Self> {
        match text.strip_prefix('#')?.len() {
            6 | 8 => Self::parse_hex(text),
            _ => None,
        }
    }

    /// Premultiplied ARGB, alpha in the top byte.
    pub fn premultiplied_argb(self) -> u32 {
        premultiply(self, u32::from(self.alpha))
    }

    /// Premultiplied ARGB with `opacity` (0 to 1) multiplied into the alpha.
    pub fn premultiplied(self, opacity: f32) -> u32 {
        self.faded(opacity).premultiplied_argb()
    }

    /// The same color with `opacity` (0 to 1) multiplied into its alpha.
    ///
    /// ```
    /// use stilra_color::Rgba;
    /// assert_eq!(Rgba::new(10, 20, 30, 200).faded(0.5), Rgba::new(10, 20, 30, 100));
    /// ```
    pub fn faded(self, opacity: f32) -> Self {
        Self {
            alpha: (f32::from(self.alpha) * opacity.clamp(0., 1.)).round() as u8,
            ..self
        }
    }

    /// Channel-wise linear mix; `weight` 0 gives `self`, 1 gives `other`.
    pub fn lerp(self, other: Self, weight: f32) -> Self {
        let mix = |from: u8, to: u8| {
            (f32::from(from) + (f32::from(to) - f32::from(from)) * weight).round() as u8
        };

        Self::new(
            mix(self.red, other.red),
            mix(self.green, other.green),
            mix(self.blue, other.blue),
            mix(self.alpha, other.alpha),
        )
    }
}

/// `#rrggbb`, or `#rrggbbaa` when not opaque.
impl fmt::Display for Rgba {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.alpha == 255 {
            write!(formatter, "#{:06x}", self.to_u32() >> 8)
        } else {
            write!(formatter, "#{:08x}", self.to_u32())
        }
    }
}

fn premultiply(color: Rgba, alpha: u32) -> u32 {
    let channel = |value: u8| (u32::from(value) * alpha + 127) / 255;

    alpha << 24 | channel(color.red) << 16 | channel(color.green) << 8 | channel(color.blue)
}
