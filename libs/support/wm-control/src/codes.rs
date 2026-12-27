//! One presented frame as the codes the output encodes.

/// One presented frame as the codes the output encodes: 10-bit PQ (BT.2020) on an HDR
/// output, 8-bit otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Codes {
    pub width: usize,
    pub height: usize,
    /// 1023 on an HDR output (PQ codes), 255 otherwise.
    pub maxval: u16,
    /// `[red, green, blue]` per pixel, row-major.
    pub rgb: Vec<[u16; 3]>,
}

impl Codes {
    /// The codes at `(column, row)`.
    pub fn at(&self, column: usize, row: usize) -> [u16; 3] {
        assert!(
            column < self.width && row < self.height,
            "pixel ({column}, {row}) outside frame {}x{}",
            self.width,
            self.height
        );

        self.rgb[row * self.width + column]
    }

    /// The `[x, y, w, h]` area, row by row.
    pub fn area(&self, [x, y, w, h]: [usize; 4]) -> Vec<[u16; 3]> {
        (y..y + h)
            .flat_map(|row| (x..x + w).map(move |column| (column, row)))
            .map(|(column, row)| self.at(column, row))
            .collect()
    }

    /// A headless dump (`P6`, 8- or 16-bit samples).
    pub fn from_ppm(bytes: &[u8]) -> Self {
        let mut fields = Vec::new();
        let mut at = 0;

        while fields.len() < 4 {
            while bytes[at].is_ascii_whitespace() {
                at += 1;
            }

            let start = at;

            while !bytes[at].is_ascii_whitespace() {
                at += 1;
            }

            fields.push(std::str::from_utf8(&bytes[start..at]).expect("PPM header"));
        }

        assert_eq!(fields[0], "P6", "headless dump format");
        let number = |index: usize| fields[index].parse::<usize>().expect("PPM number");
        let (width, height, maxval) = (number(1), number(2), number(3));
        let body = &bytes[at + 1..];
        let sample = |index: usize| {
            if maxval > 255 {
                u16::from_be_bytes([body[2 * index], body[2 * index + 1]])
            } else {
                u16::from(body[index])
            }
        };

        let rgb = (0..width * height)
            .map(|pixel| [0, 1, 2].map(|channel| sample(pixel * 3 + channel)))
            .collect();

        Self {
            width,
            height,
            maxval: maxval as u16,
            rgb,
        }
    }

    /// The codes as little-endian `u16`s, three per pixel: how `journey-wm` ships them
    /// through its frame file.
    pub fn le_bytes(&self) -> Vec<u8> {
        let codes = self.rgb.as_flattened();
        let mut bytes = vec![0; codes.len() * 2];

        for (pair, code) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(codes) {
            *pair = code.to_le_bytes();
        }

        bytes
    }

    /// Codes from [`Self::le_bytes`].
    pub fn from_le_bytes(width: usize, height: usize, maxval: u16, bytes: &[u8]) -> Self {
        assert_eq!(
            width.checked_mul(height).and_then(|n| n.checked_mul(6)),
            Some(bytes.len()),
            "codes for {width}x{height}"
        );
        let code = |pair: &[u8]| u16::from_le_bytes([pair[0], pair[1]]);
        let pixels = bytes.as_chunks::<6>().0.iter();
        let rgb = pixels.map(|p| [code(&p[0..2]), code(&p[2..4]), code(&p[4..6])]);
        let rgb: Vec<[u16; 3]> = rgb.collect();

        Self {
            width,
            height,
            maxval,
            rgb,
        }
    }
}
