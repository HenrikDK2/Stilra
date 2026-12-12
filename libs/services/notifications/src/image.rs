use std::{cell::OnceCell, collections::BTreeMap, io::Read};
use stilra_dbus::{Type, Value};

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
    paint_pixels: OnceCell<Vec<u32>>,
}

impl Image {
    pub(crate) fn from_hints(hints: &BTreeMap<&str, &Value>, icon: &str) -> Option<Self> {
        hints
            .get("image-data")
            .or_else(|| hints.get("image_data"))
            .and_then(|hint| Self::parse(hint))
            .or_else(|| {
                hints
                    .get("image-path")
                    .or_else(|| hints.get("image_path"))
                    .and_then(|hint| Self::reference(hint))
            })
            .or_else(|| Self::resolve(icon))
            .or_else(|| hints.get("icon_data").and_then(|hint| Self::parse(hint)))
    }

    pub fn paint(&self, paint: impl FnOnce((usize, usize), &[u32])) {
        let channels = if self.alpha { 4 } else { 3 };
        let pixels = self.paint_pixels.get_or_init(|| {
            let width = self.width as usize;
            let height = self.height as usize;
            let mut pixels = Vec::with_capacity(width * height);
            for row in 0..height {
                let start = row * self.stride;
                let data = &self.pixels[start..start + width * channels];
                pixels.extend(data.chunks_exact(channels).map(|pixel| {
                    let alpha = pixel.get(3).copied().unwrap_or(255);
                    let premultiply =
                        |channel| ((u32::from(channel) * u32::from(alpha) + 127) / 255) as u8;
                    u32::from_be_bytes([
                        alpha,
                        premultiply(pixel[0]),
                        premultiply(pixel[1]),
                        premultiply(pixel[2]),
                    ])
                }));
            }
            pixels
        });
        paint((self.width as usize, self.height as usize), pixels);
    }

    pub fn wire(&self) -> Value {
        Value::Struct(vec![
            Value::I32(self.width as i32),
            Value::I32(self.height as i32),
            Value::I32(self.stride as i32),
            Value::Bool(self.alpha),
            Value::I32(BITS_PER_SAMPLE),
            Value::I32(if self.alpha { 4 } else { 3 }),
            Value::Array(
                Type::Basic('y'),
                self.pixels.iter().copied().map(Value::Byte).collect(),
            ),
        ])
    }

    /// D-Bus type of the `(iiibiiay)` image-data hint.
    pub(crate) fn wire_type() -> Type {
        Type::Struct(vec![
            Type::Basic('i'),
            Type::Basic('i'),
            Type::Basic('i'),
            Type::Basic('b'),
            Type::Basic('i'),
            Type::Basic('i'),
            Type::Array(Box::new(Type::Basic('y'))),
        ])
    }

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
            Value::Array(Type::Basic('y'), bytes),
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

        if stride < row_len
            || needed_len > bytes.len()
            || bytes.len() > MAX_IMAGE_BYTES
            || (bytes.len() != needed_len
                && Some(bytes.len()) != stride.checked_mul(*height as usize))
        {
            return None;
        }

        let edge = (*width).max(*height).max(96) as usize;
        let out_width = (*width as usize * 96 / edge).max(1);
        let out_height = (*height as usize * 96 / edge).max(1);
        let channels = expected_channels as usize;
        let mut pixels = Vec::with_capacity(out_width * out_height * channels);

        for y in 0..out_height {
            for x in 0..out_width {
                let offset = y * *height as usize / out_height * stride
                    + x * *width as usize / out_width * channels;
                for value in &bytes[offset..offset + channels] {
                    let Value::Byte(byte) = value else {
                        return None;
                    };

                    pixels.push(*byte);
                }
            }
        }

        Some(Self {
            width: out_width as u32,
            height: out_height as u32,
            stride: out_width * channels,
            alpha: *alpha,
            pixels,
            paint_pixels: OnceCell::new(),
        })
    }

    pub(crate) fn reference(value: &Value) -> Option<Self> {
        let Value::String(value) = value else {
            return None;
        };

        Self::resolve(value)
    }

    pub(crate) fn resolve(value: &str) -> Option<Self> {
        if let Some(path) = crate::local_path(value) {
            let file = stilra_sys::fs::open_regular(&path).ok()?;
            let mut bytes = Vec::new();
            file.take(MAX_IMAGE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.len() > MAX_IMAGE_BYTES {
                return None;
            }

            let preview = stilra_image::Preview::decode(&bytes, 96).ok()?.image;
            let pixels = preview
                .pixels
                .into_iter()
                .flat_map(|pixel| {
                    let [a, r, g, b] = pixel.to_be_bytes();
                    [r, g, b, a]
                })
                .collect();
            return Some(Self {
                width: preview.width as u32,
                height: preview.height as u32,
                stride: preview.width * 4,
                alpha: true,
                pixels,
                paint_pixels: OnceCell::new(),
            });
        }

        if value.is_empty()
            || value.len() > 256
            || matches!(value, "." | "..")
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        {
            return None;
        }

        thread_local! {
            static ICONS: std::cell::RefCell<stilra_icons::IconLookup> =
                std::cell::RefCell::new(stilra_icons::IconLookup::new(stilra_icons::Desktop::NONE));
        }
        let image = ICONS.with(|icons| icons.borrow_mut().named(value, 96, 1))?;
        let pixels = image
            .pixels
            .into_iter()
            .flat_map(|pixel| {
                let [a, r, g, b] = pixel.to_be_bytes();
                let straight = |channel| {
                    if a == 0 {
                        0
                    } else {
                        (u32::from(channel) * 255 / u32::from(a)).min(255) as u8
                    }
                };

                [straight(r), straight(g), straight(b), a]
            })
            .collect();

        Some(Self {
            width: image.side,
            height: image.side,
            stride: image.side as usize * 4,
            alpha: true,
            pixels,
            paint_pixels: OnceCell::new(),
        })
    }
}
