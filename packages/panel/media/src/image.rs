use shared_dbus::Value;

const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const BITS_PER_SAMPLE: i32 = 8;

/// Raw `image-data` hint: RGB or RGBA bytes with row stride.
#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub alpha: bool,
    pub pixels: Vec<u8>,
}

impl Image {
    /// Parses the `(iiibiiay)` image-data hint. Rejects inconsistent sizes.
    pub(crate) fn parse(value: &Value) -> Option<Self> {
        let Value::Struct(fields) = value else {
            return None;
        };

        let [
            Value::I32(width),
            Value::I32(height),
            Value::I32(stride),
            Value::Bool(alpha),
            Value::I32(BITS_PER_SAMPLE),
            Value::I32(channels),
            Value::Array(_, bytes),
        ] = fields.as_slice()
        else {
            return None;
        };

        let expected_channels = if *alpha { 4 } else { 3 };

        if *width <= 0 || *height <= 0 || *channels != expected_channels {
            return None;
        }

        let row_len = (*width as usize).checked_mul(*channels as usize)?;
        let stride = usize::try_from(*stride).ok()?;
        let needed_len = stride
            .checked_mul(*height as usize - 1)?
            .checked_add(row_len)?;

        if stride < row_len || needed_len > bytes.len() || bytes.len() > MAX_IMAGE_BYTES {
            return None;
        }

        let pixels = bytes
            .iter()
            .map(|value| match value {
                Value::Byte(byte) => Some(*byte),
                _ => None,
            })
            .collect::<Option<_>>()?;

        Some(Self {
            width: *width as u32,
            height: *height as u32,
            stride,
            alpha: *alpha,
            pixels,
        })
    }
}
