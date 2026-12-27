//! POD type tags and fixed-size value types shared by builder and decoder.

/// Basic POD types this codec encodes and decodes.
///
/// Discriminants are the wire values from `spa/include/spa/utils/type.h`
/// (`SPA_TYPE_*`). `Bitmap`, `Sequence`, `Pointer` and `Pod` are not
/// supported and decode as [`crate::Error::Malformed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Type {
    None = 1,
    Bool = 2,
    Id = 3,
    Int = 4,
    Long = 5,
    Float = 6,
    Double = 7,
    String = 8,
    Bytes = 9,
    Rectangle = 10,
    Fraction = 11,
    Array = 13,
    Struct = 14,
    Object = 15,
    Fd = 18,
    Choice = 19,
}

impl Type {
    /// Maps a wire type id to a supported type.
    pub fn from_raw(raw: u32) -> Option<Self> {
        let pod_type = match raw {
            1 => Self::None,
            2 => Self::Bool,
            3 => Self::Id,
            4 => Self::Int,
            5 => Self::Long,
            6 => Self::Float,
            7 => Self::Double,
            8 => Self::String,
            9 => Self::Bytes,
            10 => Self::Rectangle,
            11 => Self::Fraction,
            13 => Self::Array,
            14 => Self::Struct,
            15 => Self::Object,
            18 => Self::Fd,
            19 => Self::Choice,
            _ => return None,
        };

        Some(pod_type)
    }

    /// Wire type id.
    pub fn raw(self) -> u32 {
        self as u32
    }

    /// Body size of fixed-size types; `None` for variable-size types.
    pub fn fixed_size(self) -> Option<usize> {
        match self {
            Self::None => Some(0),
            Self::Bool | Self::Id | Self::Int | Self::Float => Some(4),
            Self::Long | Self::Double | Self::Fd | Self::Rectangle | Self::Fraction => Some(8),
            Self::String | Self::Bytes | Self::Array | Self::Struct | Self::Object => None,
            Self::Choice => None,
        }
    }
}

/// Kind of a Choice POD (`enum spa_choice_type` in `spa/include/spa/pod/pod.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum ChoiceKind {
    /// No choice; the first value is current.
    None = 0,
    /// Values: default, min, max.
    Range = 1,
    /// Values: default, min, max, step.
    Step = 2,
    /// Values: default, then alternatives (by convention the default repeats).
    Enum = 3,
    /// First value is the flag mask.
    Flags = 4,
}

impl ChoiceKind {
    /// Maps a wire choice type to a kind.
    pub fn from_raw(raw: u32) -> Option<Self> {
        let kind = match raw {
            0 => Self::None,
            1 => Self::Range,
            2 => Self::Step,
            3 => Self::Enum,
            4 => Self::Flags,
            _ => return None,
        };

        Some(kind)
    }
}

/// `struct spa_rectangle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rectangle {
    pub width: u32,
    pub height: u32,
}

/// `struct spa_fraction`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Fraction {
    pub num: u32,
    pub denom: u32,
}

/// An Id value, distinct from `u32` so arrays and choices encode as Id
/// instead of Int.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Id(pub u32);

mod sealed {
    /// Writes the little-endian body of one fixed-size value.
    pub trait Encode {
        fn write_le(self, out: &mut Vec<u8>);
    }
}

/// Fixed-size value usable as an Array or Choice element.
///
/// Implemented for `i32` (Int), `i64` (Long), `f32` (Float), `f64`
/// (Double), [`Id`], [`Rectangle`] and [`Fraction`]. Sealed.
pub trait Element: Copy + sealed::Encode {
    /// POD type of each element.
    const TYPE: Type;

    /// Body size of each element in bytes.
    const SIZE: usize;
}

impl sealed::Encode for i32 {
    fn write_le(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
}

impl Element for i32 {
    const TYPE: Type = Type::Int;
    const SIZE: usize = 4;
}

impl sealed::Encode for i64 {
    fn write_le(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
}

impl Element for i64 {
    const TYPE: Type = Type::Long;
    const SIZE: usize = 8;
}

impl sealed::Encode for f32 {
    fn write_le(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
}

impl Element for f32 {
    const TYPE: Type = Type::Float;
    const SIZE: usize = 4;
}

impl sealed::Encode for f64 {
    fn write_le(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.to_le_bytes());
    }
}

impl Element for f64 {
    const TYPE: Type = Type::Double;
    const SIZE: usize = 8;
}

impl sealed::Encode for Id {
    fn write_le(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.0.to_le_bytes());
    }
}

impl Element for Id {
    const TYPE: Type = Type::Id;
    const SIZE: usize = 4;
}

impl sealed::Encode for Rectangle {
    fn write_le(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
    }
}

impl Element for Rectangle {
    const TYPE: Type = Type::Rectangle;
    const SIZE: usize = 8;
}

impl sealed::Encode for Fraction {
    fn write_le(self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.num.to_le_bytes());
        out.extend_from_slice(&self.denom.to_le_bytes());
    }
}

impl Element for Fraction {
    const TYPE: Type = Type::Fraction;
    const SIZE: usize = 8;
}
