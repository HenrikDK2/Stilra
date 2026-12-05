//! VP8 keyframe decode for still WebP.

use super::{Error, INVALID, uint24};

mod filter;
mod headers;
mod mode_table;
mod pixels;
mod residual;
mod tables;

use headers::{Header, Modes};
use pixels::Planes;
use residual::{Context, Residual};

const KEYFRAME_HEADER: usize = 10;

/// VP8 boolean range decoder. The encoder can omit zero bits at the end.
struct Bool<'a> {
    rest: &'a [u8],
    value: u32,
    range: u32,
    tail: u8,
    available: u8,
    padding: bool,
    empty: bool,
}

impl<'a> Bool<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        let (&first, rest) = bytes.split_first().unwrap_or((&0, &[]));
        Self {
            rest,
            value: u32::from(first),
            range: 255,
            tail: 0,
            available: 0,
            padding: false,
            empty: bytes.is_empty(),
        }
    }

    fn bit(&mut self, probability: u8) -> Result<bool, Error> {
        if self.empty {
            return Err(INVALID);
        }

        let split = 1 + (((self.range - 1) * u32::from(probability)) >> 8);
        let high = self.value >= split;

        if high {
            self.value -= split;
            self.range -= split;
        } else {
            self.range = split;
        }

        while self.range < 128 {
            if self.available == 0 {
                if let Some((&byte, rest)) = self.rest.split_first() {
                    self.rest = rest;
                    self.tail = byte;
                } else if !self.padding {
                    self.padding = true;
                    self.tail = 0;
                } else {
                    return Err(INVALID);
                }

                self.available = 8;
            }

            self.value = (self.value << 1) | u32::from(self.tail >> 7);
            self.tail <<= 1;
            self.available -= 1;
            self.range <<= 1;
        }

        Ok(high)
    }

    fn flag(&mut self) -> Result<bool, Error> {
        self.bit(128)
    }

    fn literal(&mut self, width: usize) -> Result<i32, Error> {
        let mut value = 0;

        for _ in 0..width {
            value = value * 2 + i32::from(self.flag()?);
        }

        Ok(value)
    }

    fn optional_signed(&mut self, width: usize) -> Result<i32, Error> {
        if !self.flag()? {
            return Ok(0);
        }

        let magnitude = self.literal(width)?;

        Ok(if self.flag()? { -magnitude } else { magnitude })
    }

    fn tree(&mut self, tree: &[i8], probabilities: &[u8]) -> Result<usize, Error> {
        let mut index = 0;

        loop {
            let branch = usize::from(self.bit(probabilities[index / 2])?);
            let entry = tree[index + branch];

            if entry <= 0 {
                return Ok((-entry) as usize);
            }

            index = entry as usize;
        }
    }
}

pub(super) fn size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    let header = bytes.get(..KEYFRAME_HEADER).ok_or(INVALID)?;
    let frame = header[0];

    if frame & 1 != 0
        || (frame >> 1) & 7 > 3
        || frame & 16 == 0
        || header[3..6] != [0x9d, 0x01, 0x2a]
    {
        return Err(INVALID);
    }

    let width = u16::from_le_bytes([header[6], header[7]]) & 0x3fff;
    let height = u16::from_le_bytes([header[8], header[9]]) & 0x3fff;

    Ok((usize::from(width), usize::from(height)))
}

pub(super) fn decode(
    bytes: &[u8],
    width: usize,
    height: usize,
    alpha: Option<&[u8]>,
) -> Result<Vec<u32>, Error> {
    let first_length = uint24(&bytes[..3]) >> 5;
    let (control, coefficients) = bytes[KEYFRAME_HEADER..]
        .split_at_checked(first_length)
        .ok_or(INVALID)?;

    if control.is_empty() {
        return Err(INVALID);
    }

    let mut control = Bool::new(control);
    let header = Header::read(&mut control)?;
    let mut tokens = partitions(coefficients, header.partitions)?;
    let columns = width.div_ceil(16);
    let rows = height.div_ceil(16);
    let mut planes = Planes::new(columns, rows);
    let mut top_modes = vec![[0; 4]; columns];
    let mut top_context = vec![Context::default(); columns];
    let mut strengths = Vec::new();

    for row in 0..rows {
        let mut left_modes = [0; 4];
        let mut left_context = Context::default();
        let token = &mut tokens[row % header.partitions];

        for col in 0..columns {
            let modes = Modes::read(&mut control, &header, &mut top_modes[col], &mut left_modes)?;
            let residual = Residual::read(
                token,
                &header,
                &modes,
                &mut top_context[col],
                &mut left_context,
            )?;
            planes.reconstruct(col, row, &modes, &residual);

            if header.filter.enabled() {
                strengths.push(header.filter.strength(
                    modes.segment,
                    modes.small,
                    residual.nonzero,
                ));
            }
        }
    }

    planes.filter(columns, &strengths, header.filter.simple);
    Ok(planes.argb(width, height, alpha))
}

fn partitions(mut bytes: &[u8], count: usize) -> Result<Vec<Bool<'_>>, Error> {
    let (lengths, data) = bytes.split_at_checked(3 * (count - 1)).ok_or(INVALID)?;
    bytes = data;
    let mut partitions = Vec::with_capacity(count);

    for length in lengths.as_chunks::<3>().0 {
        let (part, rest) = bytes.split_at_checked(uint24(length)).ok_or(INVALID)?;
        partitions.push(Bool::new(part));
        bytes = rest;
    }

    partitions.push(Bool::new(bytes));

    Ok(partitions)
}
