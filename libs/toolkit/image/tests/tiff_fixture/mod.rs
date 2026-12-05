//! Generates baseline TIFF files in every supported layout.

/// Samples of a 5x3 image: all but the first pixel differ so ordering mistakes show.
pub fn samples(count: usize) -> Vec<u8> {
    // The first pixel is a flat run so PackBits run packets are exercised.
    (0..5 * 3 * count)
        .map(|index| (index.max(3) * 7 + 3) as u8)
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Compression {
    None,
    PackBits,
    Lzw,
    Deflate,
}

pub struct Spec {
    pub big_endian: bool,
    pub photometric: u16,
    pub samples: usize,
    pub extra: Option<u16>,
    pub compression: Compression,
    pub predictor: bool,
    pub palette: bool,
    /// Rows per strip; `tile` switches to `(width, height)` tiles.
    pub strip_rows: usize,
    pub tile: Option<(usize, usize)>,
    pub size: (usize, usize),
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            big_endian: false,
            photometric: 2,
            samples: 3,
            extra: None,
            compression: Compression::None,
            predictor: false,
            palette: false,
            strip_rows: 3,
            tile: None,
            size: (5, 3),
        }
    }
}

fn packbits(raw: &[u8]) -> Vec<u8> {
    // Runs of two or more equal bytes become run packets, everything else literal packets.
    let mut output = Vec::new();
    let mut at = 0;

    while at < raw.len() {
        let run = raw[at..]
            .iter()
            .take_while(|&&byte| byte == raw[at])
            .count()
            .min(128);

        if run >= 2 {
            output.extend([(1 - run as i16) as i8 as u8, raw[at]]);
            at += run;
            continue;
        }

        let mut end = at + 1;

        while end < raw.len() && end - at < 128 && raw.get(end + 1) != Some(&raw[end]) {
            end += 1;
        }

        output.push((end - at - 1) as u8);
        output.extend_from_slice(&raw[at..end]);
        at = end;
    }

    output
}

/// LZW with literal codes only, growing code width exactly as a decoder expects.
fn lzw(raw: &[u8]) -> Vec<u8> {
    let (mut bits, mut count, mut width, mut table) = (Vec::new(), 0u32, 9, 258);
    let mut put = |code: u32, width: u32, bits: &mut Vec<u8>| {
        for shift in (0..width).rev() {
            if count % 8 == 0 {
                bits.push(0);
            }

            *bits.last_mut().unwrap() |= (((code >> shift) & 1) as u8) << (7 - count % 8);
            count += 1;
        }
    };

    put(256, width, &mut bits);

    for (index, &byte) in raw.iter().enumerate() {
        put(u32::from(byte), width, &mut bits);

        if index > 0 {
            table += 1;
        }

        if table + 1 >= 1 << width && width < 12 {
            width += 1;
        }
    }

    put(257, width, &mut bits);

    bits
}

fn zlib_stored(raw: &[u8]) -> Vec<u8> {
    let (mut low, mut high) = (1u32, 0u32);

    for &byte in raw {
        low = (low + u32::from(byte)) % 65521;
        high = (high + low) % 65521;
    }

    let mut output = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(0xffff).collect();

    for (index, block) in blocks.iter().enumerate() {
        output.push(u8::from(index + 1 == blocks.len()));
        output.extend((block.len() as u16).to_le_bytes());
        output.extend((!(block.len() as u16)).to_le_bytes());
        output.extend_from_slice(block);
    }

    output.extend((high << 16 | low).to_be_bytes());

    output
}

fn encode_unit(spec: &Spec, mut raw: Vec<u8>, row_bytes: usize) -> Vec<u8> {
    if spec.predictor {
        for row in raw.chunks_exact_mut(row_bytes) {
            for index in (spec.samples..row.len()).rev() {
                row[index] = row[index].wrapping_sub(row[index - spec.samples]);
            }
        }
    }

    match spec.compression {
        Compression::None => raw,
        Compression::PackBits => packbits(&raw),
        Compression::Lzw => lzw(&raw),
        Compression::Deflate => zlib_stored(&raw),
    }
}

/// Compressed bytes of every strip or tile, row-major.
fn compressed_units(spec: &Spec, pixels: &[u8]) -> Vec<Vec<u8>> {
    let (width, height) = spec.size;
    let (unit_width, unit_height) = spec.tile.unwrap_or((width, spec.strip_rows));
    let across = width.div_ceil(unit_width);
    let mut units = Vec::new();

    for index in 0..across * height.div_ceil(unit_height) {
        let (left, top) = (index % across * unit_width, index / across * unit_height);

        let rows = if spec.tile.is_some() {
            unit_height
        } else {
            unit_height.min(height - top)
        };
        let mut raw = vec![0; rows * unit_width * spec.samples];

        for row in 0..rows.min(height - top) {
            let visible = unit_width.min(width - left);
            let source = ((top + row) * width + left) * spec.samples;
            let target = row * unit_width * spec.samples;
            raw[target..target + visible * spec.samples]
                .copy_from_slice(&pixels[source..source + visible * spec.samples]);
        }

        units.push(encode_unit(spec, raw, unit_width * spec.samples));
    }

    units
}

pub fn build(spec: &Spec, pixels: &[u8]) -> Vec<u8> {
    let units = compressed_units(spec, pixels);
    let big = spec.big_endian;
    let short = |value: u16| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };

    let long = |value: u32| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };

    let mut file = if big {
        b"MM\0*".to_vec()
    } else {
        b"II*\0".to_vec()
    };
    file.extend(long(0));
    let mut offsets = Vec::new();

    for unit in &units {
        offsets.push(file.len() as u32);
        file.extend_from_slice(unit);
    }

    if file.len() % 2 == 1 {
        file.push(0);
    }

    let counts: Vec<u32> = units.iter().map(|unit| unit.len() as u32).collect();
    let mut entries = entries(spec, &offsets, &counts);
    entries.sort_by_key(|entry| entry.0);
    let mut fields = Vec::new();

    for (_, _, _, values) in &entries {
        if values.len() > 4 {
            fields.push(long(file.len() as u32));
            file.extend_from_slice(values);

            if file.len() % 2 == 1 {
                file.push(0);
            }
        } else {
            let mut field = [0; 4];
            field[..values.len()].copy_from_slice(values);
            fields.push(field);
        }
    }

    let directory = file.len() as u32;
    file.extend(short(entries.len() as u16));

    for ((tag, kind, count, _), field) in entries.iter().zip(fields) {
        file.extend(short(*tag));
        file.extend(short(*kind));
        file.extend(long(*count));
        file.extend(field);
    }

    file.extend(long(0));
    file[4..8].copy_from_slice(&long(directory));

    file
}

/// Directory entries as (tag, type, count, packed values); values over four bytes go out of line.
fn entries(spec: &Spec, offsets: &[u32], counts: &[u32]) -> Vec<(u16, u16, u32, Vec<u8>)> {
    let big = spec.big_endian;
    let short = |value: u16| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };

    let long = |value: u32| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };

    let (width, height) = spec.size;
    let list = |values: &[u32]| {
        values
            .iter()
            .flat_map(|&value| long(value))
            .collect::<Vec<u8>>()
    };

    let count = counts.len() as u32;

    let compression_tag = match spec.compression {
        Compression::None => 1,
        Compression::PackBits => 32773,
        Compression::Lzw => 5,
        Compression::Deflate => 8,
    };

    let mut entries: Vec<(u16, u16, u32, Vec<u8>)> = vec![
        (256, 3, 1, short(width as u16).to_vec()),
        (257, 3, 1, short(height as u16).to_vec()),
        (
            258,
            3,
            spec.samples as u32,
            (0..spec.samples).flat_map(|_| short(8)).collect(),
        ),
        (259, 3, 1, short(compression_tag).to_vec()),
        (262, 3, 1, short(spec.photometric).to_vec()),
        (277, 3, 1, short(spec.samples as u16).to_vec()),
        (
            317,
            3,
            1,
            short(if spec.predictor { 2 } else { 1 }).to_vec(),
        ),
    ];

    if let Some((tile_width, tile_height)) = spec.tile {
        entries.push((322, 3, 1, short(tile_width as u16).to_vec()));
        entries.push((323, 3, 1, short(tile_height as u16).to_vec()));
        entries.push((324, 4, count, list(offsets)));
        entries.push((325, 4, count, list(counts)));
    } else {
        entries.push((273, 4, count, list(offsets)));
        entries.push((278, 3, 1, short(spec.strip_rows as u16).to_vec()));
        entries.push((279, 4, count, list(counts)));
    }

    if spec.palette {
        let table = (0..768)
            .flat_map(|index| short(((index % 256 * 3 + index / 256 * 50) as u16 & 0xff) << 8));
        entries.push((320, 3, 768, table.collect()));
    }

    if let Some(extra) = spec.extra {
        entries.push((338, 3, 1, short(extra).to_vec()));
    }

    entries
}
