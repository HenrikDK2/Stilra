//! Entropy decoding of the DC and AC coefficients of one block.

use super::Scan;
use crate::Error;
use crate::jpeg::bits::Bits;
use crate::jpeg::{HuffmanTable, ZIGZAG};
use std::ops::RangeInclusive;

/// Largest DC difference magnitude category for 8-bit samples.
const MAX_DC_CATEGORY: u8 = 11;

/// Largest absolute DC value after prediction.
const MAX_DC_VALUE: u32 = 32767;

/// AC run-length symbol meaning "skip 16 zeros" rather than end of band.
const ZERO_RUN_16: u8 = 15;

/// Parameters for decoding the AC coefficients of one block.
pub(super) struct AcScan<'a> {
    pub(super) table: &'a HuffmanTable,
    /// Coefficients to decode, in zigzag order.
    pub(super) band: RangeInclusive<usize>,
    /// Bit position of decoded values.
    pub(super) low: u8,
    /// Successive-approximation refinement scan.
    pub(super) refine: bool,
    pub(super) progressive: bool,
}

/// Decodes the DC coefficient: a predicted difference in first scans,
/// one more bit in refinement scans.
#[inline]
pub(super) fn decode_dc(
    bits: &mut Bits<'_>,
    table: &HuffmanTable,
    block: &mut [i32; 64],
    predictor: &mut i32,
    scan: &Scan,
) -> Result<(), Error> {
    if scan.high != 0 {
        block[0] |= bits.bits(1)? << scan.low;
        return Ok(());
    }

    let category = bits.symbol(table)?;

    if category > MAX_DC_CATEGORY {
        return Err("invalid DC magnitude");
    }

    *predictor = predictor
        .checked_add(bits.signed(category)?)
        .filter(|value| value.unsigned_abs() <= MAX_DC_VALUE)
        .ok_or("invalid DC prediction")?;
    block[0] = *predictor << scan.low;
    Ok(())
}

impl AcScan<'_> {
    /// Decodes the AC band of one block; `eob_run` counts blocks still inside
    /// an end-of-band run and is shared across the blocks of a scan.
    pub(super) fn decode(
        &self,
        bits: &mut Bits<'_>,
        block: &mut [i32; 64],
        eob_run: &mut u32,
    ) -> Result<(), Error> {
        let mut position = *self.band.start();
        let end = *self.band.end();
        let refine = self.refine;
        let delta = self.delta();

        while position <= end && *eob_run == 0 {
            let symbol = bits.symbol(self.table)?;
            let zeros = symbol >> 4;
            let magnitude = symbol & 15;

            if magnitude == 0 && zeros != ZERO_RUN_16 {
                if !self.progressive && zeros != 0 {
                    return Err("invalid baseline EOB");
                }

                *eob_run = (1 << zeros) + bits.bits(zeros)? as u32;
                break;
            }

            // Value of the coefficient that becomes nonzero after the zero run.
            let value = if magnitude == 0 {
                0
            } else if refine {
                if magnitude != 1 {
                    return Err("invalid refinement");
                }

                if bits.bits(1)? != 0 { delta } else { -delta }
            } else {
                bits.signed(magnitude)? << self.low
            };

            position = self.skip_zero_run(bits, block, position, zeros)?;
            block[ZIGZAG[position]] = value;
            position += 1;
        }

        if *eob_run != 0 {
            if refine {
                for &index in &ZIGZAG[position..=end] {
                    if block[index] != 0 {
                        self.refine_nonzero(bits, &mut block[index])?;
                    }
                }
            }

            *eob_run -= 1;
        }

        Ok(())
    }

    /// Value step of one bit at the scan's approximation position.
    #[inline]
    fn delta(&self) -> i32 {
        1 << self.low
    }

    /// Advances from `position` past `zeros` zero coefficients, refining nonzero
    /// ones on the way, and returns the position of the next zero coefficient.
    #[inline]
    fn skip_zero_run(
        &self,
        bits: &mut Bits<'_>,
        block: &mut [i32; 64],
        mut position: usize,
        mut zeros: u8,
    ) -> Result<usize, Error> {
        let end = *self.band.end();

        while position <= end {
            let coefficient = &mut block[ZIGZAG[position]];

            if *coefficient != 0 {
                self.refine_nonzero(bits, coefficient)?;
            } else if zeros != 0 {
                zeros -= 1;
            } else {
                return Ok(position);
            }

            position += 1;
        }

        Err("AC run exceeds block")
    }

    /// In refinement scans, reads a correction bit for an already nonzero coefficient.
    #[inline]
    fn refine_nonzero(&self, bits: &mut Bits<'_>, coefficient: &mut i32) -> Result<(), Error> {
        let delta = self.delta();

        if self.refine && bits.bits(1)? != 0 && *coefficient & delta == 0 {
            *coefficient += if *coefficient < 0 { -delta } else { delta };
        }

        Ok(())
    }
}
