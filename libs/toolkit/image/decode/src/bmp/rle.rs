use super::{Dib, RLE4, nibble};
use crate::Error;

fn take<'a>(input: &mut &'a [u8], count: usize) -> Result<&'a [u8], Error> {
    let (head, tail) = input.split_at_checked(count).ok_or("truncated BMP RLE")?;
    *input = tail;

    Ok(head)
}

/// Decoded pixels always allowed, whatever the compressed length.
const FREE_RLE_PIXELS: usize = 1 << 20;
/// Each 2-byte BMP RLE run encodes at most 255 pixels (<= 128 pixels/byte).
const MAX_RLE_EXPANSION: usize = 128;

impl Dib {
    pub(super) fn decode_rle(&self, mut data: &[u8]) -> Result<Vec<u32>, Error> {
        if data.len() < 2 {
            return Err("truncated BMP RLE");
        }

        let count = self
            .width
            .checked_mul(self.height)
            .ok_or("unsupported image dimensions")?;

        if count > FREE_RLE_PIXELS && count / MAX_RLE_EXPANSION > data.len() {
            return Err("BMP RLE image larger than its data allows");
        }

        let mut pixels = vec![self.palette[0]; count];
        let four_bit = self.compression == RLE4;
        let mut x = 0;
        let mut y = 0;

        loop {
            let command = take(&mut data, 2)?;
            let count = usize::from(command[0]);
            let value = usize::from(command[1]);
            let literal = count == 0;

            let length = match (literal, value) {
                (true, 0) if y < self.height => {
                    x = 0;
                    y += 1;
                    continue;
                }
                (true, 1) => return Ok(pixels),
                (true, 2) => {
                    let delta = take(&mut data, 2)?;
                    x += usize::from(delta[0]);
                    y += usize::from(delta[1]);

                    if x > self.width || y >= self.height {
                        return Err("invalid BMP RLE delta");
                    }

                    continue;
                }
                (true, _) => value,
                (false, _) => count,
            };

            if y >= self.height || x + length > self.width {
                return Err("invalid BMP RLE run");
            }

            let payload = if literal {
                let length = if four_bit { length.div_ceil(2) } else { length };
                take(&mut data, length.next_multiple_of(2))?
            } else {
                &command[1..]
            };
            let start = (self.height - 1 - y) * self.width + x;

            for (index, pixel) in pixels[start..start + length].iter_mut().enumerate() {
                let color = match (literal, four_bit) {
                    (true, true) => nibble(payload[index / 2], index),
                    (false, true) => nibble(payload[0], index),
                    (true, false) => payload[index],
                    (false, false) => payload[0],
                };

                *pixel = self.index(color)?;
            }

            x += length;
        }
    }
}
