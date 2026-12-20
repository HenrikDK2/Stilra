//! First image file directory of a baseline TIFF, validated into a decode plan.

use crate::{Error, dimensions};

const TAG_WIDTH: u16 = 256;
const TAG_HEIGHT: u16 = 257;
const TAG_BITS: u16 = 258;
const TAG_COMPRESSION: u16 = 259;
const TAG_PHOTOMETRIC: u16 = 262;
const TAG_STRIP_OFFSETS: u16 = 273;
const TAG_ORIENTATION: u16 = 274;
const TAG_SAMPLES: u16 = 277;
const TAG_ROWS_PER_STRIP: u16 = 278;
const TAG_STRIP_COUNTS: u16 = 279;
const TAG_PLANAR: u16 = 284;
const TAG_PREDICTOR: u16 = 317;
const TAG_PALETTE: u16 = 320;
const TAG_TILE_WIDTH: u16 = 322;
const TAG_TILE_HEIGHT: u16 = 323;
const TAG_TILE_OFFSETS: u16 = 324;
const TAG_TILE_COUNTS: u16 = 325;
const TAG_EXTRA_SAMPLES: u16 = 338;
const TAG_SAMPLE_FORMAT: u16 = 339;

const ENTRY_LEN: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    None,
    Lzw,
    Deflate,
    PackBits,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Color {
    WhiteIsZero,
    BlackIsZero,
    Rgb,
    Palette,
}

/// Where compressed pixel data lives: full-width strips or fixed-size tiles.
pub struct Layout {
    /// Unit size in pixels; strips span the whole image width.
    pub unit: (usize, usize),
    pub tiled: bool,
    /// `(offset, length)` of each unit's compressed bytes, row-major.
    pub units: Vec<(usize, usize)>,
}

pub struct Plan {
    pub orientation: u8,
    pub width: usize,
    pub height: usize,
    pub color: Color,
    pub samples: usize,
    pub alpha: Alpha,
    pub compression: Compression,
    pub horizontal_predictor: bool,
    /// ARGB entries, present for palette images.
    pub palette: Vec<u32>,
    pub layout: Layout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Alpha {
    None,
    Straight,
    Premultiplied,
}

#[derive(Clone, Copy)]
pub struct Order {
    little: bool,
}

impl Order {
    pub fn u16(self, bytes: &[u8], at: usize) -> Result<u16, Error> {
        let raw: [u8; 2] = field(bytes, at)?;

        Ok(if self.little {
            u16::from_le_bytes(raw)
        } else {
            u16::from_be_bytes(raw)
        })
    }

    pub fn u32(self, bytes: &[u8], at: usize) -> Result<u32, Error> {
        let raw: [u8; 4] = field(bytes, at)?;

        Ok(if self.little {
            u32::from_le_bytes(raw)
        } else {
            u32::from_be_bytes(raw)
        })
    }
}

fn field<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], Error> {
    bytes
        .get(at..at.checked_add(N).ok_or("truncated tiff")?)
        .and_then(|slice| slice.try_into().ok())
        .ok_or("truncated tiff")
}

struct Entry {
    tag: u16,
    kind: u16,
    count: usize,
    /// Offset of the 4-byte value field.
    field: usize,
}

struct Directory<'a> {
    bytes: &'a [u8],
    order: Order,
    entries: Vec<Entry>,
}

impl Directory<'_> {
    fn entry(&self, tag: u16) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.tag == tag)
    }

    /// All values of a BYTE, SHORT or LONG entry; the count is bounded by the file size.
    fn values(&self, tag: u16) -> Result<Option<Vec<u32>>, Error> {
        let Some(entry) = self.entry(tag) else {
            return Ok(None);
        };

        let width = match entry.kind {
            1 => 1,
            3 => 2,
            4 => 4,
            _ => return Err("unsupported tiff field type"),
        };

        let length = entry.count.checked_mul(width).ok_or("truncated tiff")?;

        let start = if length <= 4 {
            entry.field
        } else {
            self.order.u32(self.bytes, entry.field)? as usize
        };

        let data = self
            .bytes
            .get(start..start.checked_add(length).ok_or("truncated tiff")?)
            .ok_or("truncated tiff")?;

        (0..entry.count)
            .map(|index| match width {
                1 => Ok(u32::from(data[index])),
                2 => self.order.u16(data, index * 2).map(u32::from),
                _ => self.order.u32(data, index * 4),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    }

    fn single(&self, tag: u16) -> Result<Option<usize>, Error> {
        Ok(self
            .values(tag)?
            .and_then(|values| values.first().copied())
            .map(|value| value as usize))
    }

    fn orientation(&self) -> Result<u8, Error> {
        match self.single(TAG_ORIENTATION)?.unwrap_or(1) {
            value @ 1..=8 => Ok(value as u8),
            _ => Err("invalid tiff orientation"),
        }
    }

    fn required(&self, tag: u16) -> Result<usize, Error> {
        self.single(tag)?.ok_or("missing tiff field")
    }
}

fn directory(bytes: &[u8]) -> Result<Directory<'_>, Error> {
    let order = match bytes.get(..4) {
        Some(b"II*\0") => Order { little: true },
        Some(b"MM\0*") => Order { little: false },
        _ => return Err("not a tiff"),
    };

    let start = order.u32(bytes, 4)? as usize;
    let count = usize::from(order.u16(bytes, start)?);
    let mut entries = Vec::with_capacity(count);

    for index in 0..count {
        let at = start + 2 + index * ENTRY_LEN;

        entries.push(Entry {
            tag: order.u16(bytes, at)?,
            kind: order.u16(bytes, at + 2)?,
            count: order.u32(bytes, at + 4)? as usize,
            field: at + 8,
        });
    }

    Ok(Directory {
        bytes,
        order,
        entries,
    })
}

/// Image dimensions without validating the rest.
pub fn size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    let directory = directory(bytes)?;

    let width = directory.required(TAG_WIDTH)?;
    let height = directory.required(TAG_HEIGHT)?;
    Ok(if directory.orientation()? >= 5 {
        (height, width)
    } else {
        (width, height)
    })
}

pub fn plan(bytes: &[u8]) -> Result<Plan, Error> {
    let directory = directory(bytes)?;
    let width = directory.required(TAG_WIDTH)?;
    let height = directory.required(TAG_HEIGHT)?;
    dimensions(width, height)?;

    let samples = directory.single(TAG_SAMPLES)?.unwrap_or(1);
    let bits = directory.values(TAG_BITS)?.unwrap_or_else(|| vec![1]);

    if bits.len() != samples && bits.len() != 1 || bits.iter().any(|&depth| depth != 8) {
        return Err("unsupported tiff bit depth");
    }

    if directory
        .values(TAG_SAMPLE_FORMAT)?
        .is_some_and(|formats| formats.iter().any(|&kind| kind != 1))
    {
        return Err("unsupported tiff sample format");
    }

    if directory.single(TAG_PLANAR)?.unwrap_or(1) != 1 {
        return Err("planar tiff is unsupported");
    }

    let compression = match directory.single(TAG_COMPRESSION)?.unwrap_or(1) {
        1 => Compression::None,
        5 => Compression::Lzw,
        8 | 32946 => Compression::Deflate,
        32773 => Compression::PackBits,
        _ => return Err("unsupported tiff compression"),
    };

    let color = match directory.required(TAG_PHOTOMETRIC)? {
        0 => Color::WhiteIsZero,
        1 => Color::BlackIsZero,
        2 => Color::Rgb,
        3 => Color::Palette,
        _ => return Err("unsupported tiff color model"),
    };

    let base = match color {
        Color::Rgb => 3,
        _ => 1,
    };

    let alpha = match (
        samples.checked_sub(base),
        directory.values(TAG_EXTRA_SAMPLES)?,
    ) {
        (Some(0), _) => Alpha::None,
        (Some(1), Some(extra)) if color != Color::Palette => match extra.first() {
            Some(1) => Alpha::Premultiplied,
            Some(2) => Alpha::Straight,
            _ => Alpha::None,
        },
        (Some(_), _) if color != Color::Palette => Alpha::None,
        _ => return Err("unsupported tiff sample count"),
    };

    if samples > 4 {
        return Err("unsupported tiff sample count");
    }

    let palette = match (color, directory.values(TAG_PALETTE)?) {
        (Color::Palette, Some(table)) if table.len() == 3 * 256 => (0..256)
            .map(|index| {
                let [red, green, blue] = [0, 256, 512].map(|base| table[base + index] >> 8);
                0xff00_0000 | red << 16 | green << 8 | blue
            })
            .collect(),
        (Color::Palette, _) => return Err("unsupported tiff palette"),
        _ => Vec::new(),
    };

    let predictor = directory.single(TAG_PREDICTOR)?.unwrap_or(1);

    if !matches!(predictor, 1 | 2) {
        return Err("unsupported tiff predictor");
    }

    Ok(Plan {
        orientation: directory.orientation()?,
        width,
        height,
        color,
        samples,
        alpha,
        compression,
        horizontal_predictor: predictor == 2,
        palette,
        layout: layout(&directory, width, height)?,
    })
}

fn layout(directory: &Directory<'_>, width: usize, height: usize) -> Result<Layout, Error> {
    let tiled = directory.entry(TAG_TILE_OFFSETS).is_some();

    let (unit, offsets, counts) = if tiled {
        let unit = (
            directory.required(TAG_TILE_WIDTH)?,
            directory.required(TAG_TILE_HEIGHT)?,
        );
        (unit, TAG_TILE_OFFSETS, TAG_TILE_COUNTS)
    } else {
        let rows = directory.single(TAG_ROWS_PER_STRIP)?.unwrap_or(height);
        (
            (width, rows.min(height)),
            TAG_STRIP_OFFSETS,
            TAG_STRIP_COUNTS,
        )
    };

    dimensions(unit.0, unit.1)?;

    let tiles_across = width.div_ceil(unit.0);
    let tiles_down = height.div_ceil(unit.1);

    if tiled {
        let total_width = tiles_across
            .checked_mul(unit.0)
            .ok_or("unsupported image dimensions")?;
        let total_height = tiles_down
            .checked_mul(unit.1)
            .ok_or("unsupported image dimensions")?;
        dimensions(total_width, total_height)?;
    }

    let expected = tiles_across
        .checked_mul(tiles_down)
        .ok_or("unsupported image dimensions")?;
    let offsets = directory.values(offsets)?.ok_or("missing tiff offsets")?;
    let counts = directory
        .values(counts)?
        .ok_or("missing tiff byte counts")?;

    if offsets.len() != expected || counts.len() != expected {
        return Err("inconsistent tiff unit count");
    }

    let units = offsets
        .into_iter()
        .zip(counts)
        .map(|(offset, length)| {
            let (offset, length) = (offset as usize, length as usize);
            let end = offset.checked_add(length).ok_or("truncated tiff")?;

            if end > directory.bytes.len() {
                return Err("truncated tiff");
            }

            Ok((offset, length))
        })
        .collect::<Result<_, Error>>()?;

    Ok(Layout { unit, tiled, units })
}
