//! PNG decoder: all standard color types and bit depths, with Adam7 interlacing.

mod chunks;
mod rows;

use crate::{Error, Image, dimensions, inflate};
use chunks::be_u32;

const IHDR_LEN: usize = 13;

pub(super) fn icon_depth(chunks: &[u8]) -> Result<u16, Error> {
    let prefix = chunks.get(..8).ok_or("truncated PNG header")?;

    if be_u32(&prefix[..4])? as usize != IHDR_LEN || &prefix[4..] != b"IHDR" {
        return Err("missing PNG header");
    }

    let data = chunks.get(8..8 + IHDR_LEN).ok_or("truncated PNG header")?;
    let header = Header::parse(data)?;

    Ok((header.channels * header.depth) as u16)
}

/// Color type field of IHDR.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorType {
    Grayscale,
    Rgb,
    Indexed,
    GrayscaleAlpha,
    Rgba,
}

impl ColorType {
    /// Validates a color type and bit depth pair from IHDR.
    fn parse(value: u8, depth: usize) -> Result<Self, Error> {
        let color = match (value, depth) {
            (0, 1 | 2 | 4 | 8 | 16) => Self::Grayscale,
            (3, 1 | 2 | 4 | 8) => Self::Indexed,
            (2, 8 | 16) => Self::Rgb,
            (4, 8 | 16) => Self::GrayscaleAlpha,
            (6, 8 | 16) => Self::Rgba,
            _ => return Err("invalid PNG sample format"),
        };

        Ok(color)
    }

    fn channels(self) -> usize {
        match self {
            Self::Grayscale | Self::Indexed => 1,
            Self::GrayscaleAlpha => 2,
            Self::Rgb => 3,
            Self::Rgba => 4,
        }
    }
}

/// Parsed IHDR chunk.
struct Header {
    width: usize,
    height: usize,
    /// Bits per sample: 1, 2, 4, 8 or 16.
    depth: usize,
    color: ColorType,
    /// Samples per pixel, derived from `color`.
    channels: usize,
    interlaced: bool,
}

impl Header {
    fn parse(data: &[u8]) -> Result<Self, Error> {
        if data.len() != IHDR_LEN {
            return Err("invalid IHDR size");
        }

        let width = be_u32(&data[..4])? as usize;
        let height = be_u32(&data[4..8])? as usize;
        dimensions(width, height)?;

        let depth = data[8] as usize;
        let color = ColorType::parse(data[9], depth)?;

        // Compression and filter methods must be 0; interlace 0 (none) or 1 (Adam7).
        let compression = data[10];
        let filter_method = data[11];
        let interlace = data[12];

        if compression != 0 || filter_method != 0 || interlace > 1 {
            return Err("unsupported PNG encoding");
        }

        Ok(Self {
            width,
            height,
            depth,
            color,
            channels: color.channels(),
            interlaced: interlace == 1,
        })
    }

    /// Bytes per complete pixel, at least 1; the filter byte distance.
    fn filter_stride(&self) -> usize {
        (self.channels * self.depth).div_ceil(8)
    }

    /// Non-empty passes in stream order: seven for Adam7, else one.
    fn passes(&self) -> impl Iterator<Item = Pass> + Clone + '_ {
        let grids = if self.interlaced {
            &ADAM7[..]
        } else {
            &[FULL_GRID][..]
        };

        grids.iter().filter_map(|&grid| {
            let columns = self.width.saturating_sub(grid.x).div_ceil(grid.x_step);
            let rows = self.height.saturating_sub(grid.y).div_ceil(grid.y_step);
            let row_bytes = (columns * self.channels * self.depth).div_ceil(8);
            (columns > 0 && rows > 0).then_some(Pass {
                grid,
                columns,
                rows,
                row_bytes,
            })
        })
    }
}

/// Pixels of one pass: every `x_step`th column from `x`, every `y_step`th row from `y`.
#[derive(Clone, Copy)]
struct Grid {
    x: usize,
    y: usize,
    x_step: usize,
    y_step: usize,
}

const fn grid(x: usize, y: usize, x_step: usize, y_step: usize) -> Grid {
    Grid {
        x,
        y,
        x_step,
        y_step,
    }
}

const FULL_GRID: Grid = grid(0, 0, 1, 1);

const ADAM7: [Grid; 7] = [
    grid(0, 0, 8, 8),
    grid(4, 0, 8, 8),
    grid(0, 4, 4, 8),
    grid(2, 0, 4, 4),
    grid(0, 2, 2, 4),
    grid(1, 0, 2, 2),
    grid(0, 1, 1, 2),
];

/// Geometry of one non-empty pass (Adam7 pass or the whole image).
#[derive(Clone, Copy)]
struct Pass {
    grid: Grid,
    columns: usize,
    rows: usize,
    /// Unfiltered bytes per row, excluding the filter type byte.
    row_bytes: usize,
}

impl Pass {
    /// Bytes this pass occupies in the inflated stream.
    fn stream_len(&self) -> usize {
        self.rows * (self.row_bytes + 1)
    }
}

/// Collects inflated bytes into scanlines, unfilters them and writes pixels.
struct Scanlines<'a, P> {
    header: &'a Header,
    colors: rows::ColorChunks<'a>,
    pixels: Vec<u32>,
    passes: P,
    /// Pass being filled; `None` after the last pass.
    pass: Option<Pass>,
    /// Row index within the current pass.
    row_number: usize,
    /// Filter byte and data of the row being collected.
    pending: Vec<u8>,
    /// Previous unfiltered row of this pass, or empty at a pass start.
    previous: Vec<u8>,
}

impl<P: Iterator<Item = Pass>> Scanlines<'_, P> {
    /// Consumes the next piece of inflated data, finishing every row it completes.
    fn push(&mut self, mut data: &[u8]) -> Result<(), Error> {
        while !data.is_empty() {
            let pass = self.pass.ok_or("excess PNG rows")?;
            let line_len = pass.row_bytes + 1;
            let count = (line_len - self.pending.len()).min(data.len());
            self.pending.extend_from_slice(&data[..count]);
            data = &data[count..];

            if self.pending.len() == line_len {
                self.finish_row(pass)?;
            }
        }

        Ok(())
    }

    /// Unfilters the complete row in `pending`, writes its pixels and advances
    /// to the next row or pass.
    fn finish_row(&mut self, pass: Pass) -> Result<(), Error> {
        let line_len = pass.row_bytes + 1;
        self.previous.resize(line_len, 0);

        let filter = self.pending[0];
        let stride = self.header.filter_stride();
        rows::unfilter(&mut self.pending[1..], &self.previous[1..], stride, filter)?;

        let grid = pass.grid;
        let width = self.header.width;
        let start = (grid.y + self.row_number * grid.y_step) * width + grid.x;
        let end = start + (pass.columns - 1) * grid.x_step + 1;
        self.header.write_row(
            &mut self.pixels[start..end],
            &self.pending[1..],
            grid.x_step,
            self.colors,
        )?;

        std::mem::swap(&mut self.previous, &mut self.pending);
        self.pending.clear();
        self.row_number += 1;

        if self.row_number == pass.rows {
            self.pass = self.passes.next();
            self.row_number = 0;
            self.previous.clear();
        }

        Ok(())
    }
}

/// Checks PLTE and tRNS against the color type.
fn check_color_chunks(header: &Header, colors: rows::ColorChunks<'_>) -> Result<(), Error> {
    let palette_entries = colors.palette.len() / 3;
    let bad_palette = header.color == ColorType::Indexed
        && (palette_entries == 0 || palette_entries > 1 << header.depth);

    let transparency_len = colors.transparency.len();

    let transparency_fits = match header.color {
        ColorType::Grayscale => transparency_len == 2,
        ColorType::Rgb => transparency_len == 6,
        ColorType::Indexed => transparency_len <= palette_entries,
        ColorType::GrayscaleAlpha | ColorType::Rgba => false,
    };

    let bad_transparency = transparency_len != 0 && !transparency_fits;

    if bad_palette || bad_transparency {
        return Err("invalid PNG palette or transparency");
    }

    Ok(())
}

/// Decodes the chunk stream that follows the PNG signature.
pub fn decode(data: &[u8]) -> Result<Image, Error> {
    let chunks = chunks::read(data)?;
    let header = &chunks.header;
    let colors = rows::ColorChunks {
        palette: chunks.palette,
        transparency: chunks.transparency,
    };

    check_color_chunks(header, colors)?;

    let inflated_len = header.passes().map(|pass| pass.stream_len()).sum();
    let mut passes = header.passes();
    let mut scanlines = Scanlines {
        header,
        colors,
        pixels: vec![0; header.width * header.height],
        pass: passes.next(),
        passes,
        row_number: 0,
        pending: Vec::new(),
        previous: Vec::new(),
    };

    inflate::decode(&chunks.compressed, inflated_len, |data| {
        scanlines.push(data)
    })?;

    Ok(Image {
        width: header.width,
        height: header.height,
        pixels: scanlines.pixels,
    })
}
