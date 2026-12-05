use super::{Bits, Error, INVALID, dimensions, prefix::Tree};

// VP8L two-dimensional distance codes, packed as vertical and biased horizontal offsets.
const NEIGHBORS: [u8; 120] = [
    0x18, 0x07, 0x17, 0x19, 0x28, 0x06, 0x27, 0x29, 0x16, 0x1a, 0x26, 0x2a, 0x38, 0x05, 0x37, 0x39,
    0x15, 0x1b, 0x36, 0x3a, 0x25, 0x2b, 0x48, 0x04, 0x47, 0x49, 0x14, 0x1c, 0x35, 0x3b, 0x46, 0x4a,
    0x24, 0x2c, 0x58, 0x45, 0x4b, 0x34, 0x3c, 0x03, 0x57, 0x59, 0x13, 0x1d, 0x56, 0x5a, 0x23, 0x2d,
    0x44, 0x4c, 0x55, 0x5b, 0x33, 0x3d, 0x68, 0x02, 0x67, 0x69, 0x12, 0x1e, 0x66, 0x6a, 0x22, 0x2e,
    0x54, 0x5c, 0x43, 0x4d, 0x65, 0x6b, 0x32, 0x3e, 0x78, 0x01, 0x77, 0x79, 0x53, 0x5d, 0x11, 0x1f,
    0x64, 0x6c, 0x42, 0x4e, 0x76, 0x7a, 0x21, 0x2f, 0x75, 0x7b, 0x31, 0x3f, 0x63, 0x6d, 0x52, 0x5e,
    0x00, 0x74, 0x7c, 0x41, 0x4f, 0x10, 0x20, 0x62, 0x6e, 0x30, 0x73, 0x7d, 0x51, 0x5f, 0x40, 0x72,
    0x7e, 0x61, 0x6f, 0x50, 0x71, 0x7f, 0x60, 0x70,
];

type Group = [Tree; 5];

struct Codes {
    groups: Vec<Group>,
    map: Vec<u32>,
    shift: usize,
    columns: usize,
}

impl Codes {
    fn read(
        bits: &mut Bits<'_>,
        width: usize,
        height: usize,
        main: bool,
        cache: usize,
    ) -> Result<Self, Error> {
        let mut shift = 0;
        let mut columns = 1;
        let mut map = Vec::new();
        let mut used = vec![true];

        if main && bits.read(1)? != 0 {
            shift = bits.read(3)? + 2;
            columns = width.div_ceil(1 << shift);
            map = decode(bits, columns, height.div_ceil(1 << shift), false)?;

            for entry in &mut map {
                *entry = (*entry >> 8) & 0xffff;
            }

            used = vec![false; map.iter().copied().max().ok_or(INVALID)? as usize + 1];

            for &entry in &map {
                used[entry as usize] = true;
            }
        }

        let mut remap = vec![0; used.len()];
        let mut groups = Vec::new();
        let mut symbols = 0;

        for (index, used) in used.into_iter().enumerate() {
            let group = [
                Tree::read(bits, 280 + cache)?,
                Tree::read(bits, 256)?,
                Tree::read(bits, 256)?,
                Tree::read(bits, 256)?,
                Tree::read(bits, 40)?,
            ];

            if used {
                symbols += group.iter().map(Tree::symbol_count).sum::<usize>();

                if symbols > 2_000_000 {
                    return Err("WebP prefix tables exceed memory limit");
                }

                remap[index] = groups.len() as u32;
                groups.push(group);
            }
        }

        for entry in &mut map {
            *entry = remap[*entry as usize];
        }

        Ok(Self {
            groups,
            map,
            shift,
            columns,
        })
    }

    fn at(&self, index: usize, width: usize) -> &Group {
        let group = if self.map.is_empty() {
            0
        } else {
            let row = (index / width) >> self.shift;
            let col = (index % width) >> self.shift;
            self.map[row * self.columns + col] as usize
        };

        &self.groups[group]
    }
}

pub(super) fn decode(
    bits: &mut Bits<'_>,
    width: usize,
    height: usize,
    main: bool,
) -> Result<Vec<u32>, Error> {
    let count = dimensions(width, height)?;

    let cache_bits = if bits.read(1)? != 0 {
        let count = bits.read(4)?;

        if !(1..=11).contains(&count) {
            return Err(INVALID);
        }

        count
    } else {
        0
    };

    let mut cache = if cache_bits > 0 {
        vec![0; 1 << cache_bits]
    } else {
        Vec::new()
    };
    let codes = Codes::read(bits, width, height, main, cache.len())?;
    let mut pixels = Vec::<u32>::new();
    let mut cached = 0;

    while pixels.len() < count {
        if pixels.capacity() - pixels.len() < (count - pixels.len()).min(4096) {
            let capacity = count.min(pixels.capacity().saturating_mul(2).max(pixels.len() + 4096));
            pixels
                .try_reserve_exact(capacity - pixels.len())
                .map_err(|_| INVALID)?;
        }

        let [green, red, blue, alpha, distance] = codes.at(pixels.len(), width);

        match green.symbol(bits)? {
            green @ 0..=255 => {
                let red = red.symbol(bits)? as u8;
                let blue = blue.symbol(bits)? as u8;
                let alpha = alpha.symbol(bits)? as u8;
                pixels.push(u32::from_be_bytes([alpha, red, green as u8, blue]));
            }
            length @ 256..=279 => {
                let length = expand(bits, length - 256)?;
                let prefix = distance.symbol(bits)?;
                let distance = expand(bits, prefix)?;

                let offset = if distance <= NEIGHBORS.len() {
                    let code = NEIGHBORS[distance - 1];
                    ((usize::from(code >> 4) * width + 8) as isize - isize::from(code & 15)).max(1)
                        as usize
                } else {
                    distance - NEIGHBORS.len()
                };

                if offset > pixels.len() || length > count - pixels.len() {
                    return Err(INVALID);
                }

                for _ in 0..length {
                    pixels.push(pixels[pixels.len() - offset]);
                }
            }
            key => {
                let key = key - 280;

                if key >= cache.len() {
                    return Err(INVALID);
                }

                for &pixel in &pixels[cached..] {
                    let slot = pixel.wrapping_mul(0x1e35a7bd) >> (32 - cache_bits);
                    cache[slot as usize] = pixel;
                }

                cached = pixels.len();
                pixels.push(cache[key]);
            }
        }
    }

    Ok(pixels)
}

fn expand(bits: &mut Bits<'_>, prefix: usize) -> Result<usize, Error> {
    if prefix < 4 {
        return Ok(prefix + 1);
    }

    let extra = (prefix - 2) >> 1;

    Ok(((2 + (prefix & 1)) << extra) + bits.read(extra)? + 1)
}
