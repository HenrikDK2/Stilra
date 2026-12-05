use super::{Bool, Error, INVALID, filter::Filter, mode_table, tables};

pub(super) type Probabilities = [[u8; 11]; 96];

#[derive(Clone, Copy)]
pub(super) struct Quantizers {
    pub y: [i32; 2],
    pub y2: [i32; 2],
    pub uv: [i32; 2],
}

#[derive(Default)]
struct Segments {
    active: bool,
    absolute: bool,
    probabilities: Option<[u8; 3]>,
    quantizers: [i32; 4],
    filters: [i32; 4],
}

impl Segments {
    fn read(bits: &mut Bool<'_>) -> Result<Self, Error> {
        let mut segments = Self {
            active: bits.flag()?,
            ..Self::default()
        };

        if segments.active {
            let map = bits.flag()?;

            if bits.flag()? {
                segments.absolute = bits.flag()?;

                for quant in &mut segments.quantizers {
                    *quant = bits.optional_signed(7)?;
                }

                for filter in &mut segments.filters {
                    *filter = bits.optional_signed(6)?;
                }
            }

            if map {
                let mut probabilities = [255; 3];

                for probability in &mut probabilities {
                    if bits.flag()? {
                        *probability = bits.literal(8)? as u8;
                    }
                }

                segments.probabilities = Some(probabilities);
            }
        }

        Ok(segments)
    }

    fn adjusted(&self, base: i32, deltas: [i32; 4]) -> [i32; 4] {
        if !self.active {
            [base; 4]
        } else if self.absolute {
            deltas
        } else {
            deltas.map(|delta| base + delta)
        }
    }
}

pub(super) struct Header {
    segment_probabilities: Option<[u8; 3]>,
    pub filter: Filter,
    pub partitions: usize,
    pub quantizers: [Quantizers; 4],
    pub coefficients: Probabilities,
    skip: Option<u8>,
}

impl Header {
    pub(super) fn read(bits: &mut Bool<'_>) -> Result<Self, Error> {
        if bits.flag()? {
            return Err(INVALID);
        }

        let _clamp = bits.flag()?;
        let segments = Segments::read(bits)?;
        let simple = bits.flag()?;
        let level = bits.literal(6)?;
        let sharpness = bits.literal(3)?;
        let mut deltas = [0; 8];

        if bits.flag()? && bits.flag()? {
            for delta in &mut deltas {
                *delta = bits.optional_signed(6)?;
            }
        }

        let filter = Filter::new(
            simple,
            level,
            sharpness,
            segments.adjusted(level, segments.filters),
            deltas[0],
            deltas[4],
        );
        let partitions = 1 << bits.literal(2)?;
        let quantizers = read_quantizers(bits, &segments)?;
        let _refresh_entropy = bits.flag()?;
        let mut coefficients = tables::DEFAULT_COEFF;

        for (row, update) in coefficients.iter_mut().zip(tables::UPDATE_COEFF) {
            for (probability, update) in row.iter_mut().zip(update) {
                if bits.bit(update)? {
                    *probability = bits.literal(8)? as u8;
                }
            }
        }

        let skip = if bits.flag()? {
            Some(bits.literal(8)? as u8)
        } else {
            None
        };

        Ok(Self {
            segment_probabilities: segments.probabilities,
            filter,
            partitions,
            quantizers,
            coefficients,
            skip,
        })
    }
}

fn read_quantizers(bits: &mut Bool<'_>, segments: &Segments) -> Result<[Quantizers; 4], Error> {
    let base = bits.literal(7)?;
    let luma_delta = bits.optional_signed(4)?;
    let walsh_low = bits.optional_signed(4)?;
    let walsh_high = bits.optional_signed(4)?;
    let chroma_low = bits.optional_signed(4)?;
    let chroma_high = bits.optional_signed(4)?;
    let dc = |q: i32| tables::DC_QUANT[q.clamp(0, 127) as usize];
    let ac = |q: i32| tables::AC_QUANT[q.clamp(0, 127) as usize];

    Ok(segments
        .adjusted(base, segments.quantizers)
        .map(|q| Quantizers {
            y: [dc(q + luma_delta), ac(q)],
            y2: [
                dc(q + walsh_low) * 2,
                (ac(q + walsh_high) * 155 / 100).max(8),
            ],
            uv: [dc((q + chroma_low).min(117)), ac(q + chroma_high)],
        }))
}

pub(super) const DC: usize = 0;
pub(super) const TRUE_MOTION: usize = 1;
pub(super) const VERTICAL: usize = 2;
pub(super) const HORIZONTAL: usize = 3;
const SUBBLOCK: usize = 4;

pub(super) struct Modes {
    pub segment: usize,
    pub skip: bool,
    pub small: bool,
    pub luma: [usize; 16],
    pub chroma: usize,
}

impl Modes {
    pub(super) fn read(
        bits: &mut Bool<'_>,
        header: &Header,
        top: &mut [usize; 4],
        left: &mut [usize; 4],
    ) -> Result<Self, Error> {
        let segment = if let Some(probabilities) = header.segment_probabilities {
            bits.tree(&[2, 4, 0, -1, -2, -3], &probabilities)?
        } else {
            0
        };

        let skip = if let Some(probability) = header.skip {
            bits.bit(probability)?
        } else {
            false
        };

        let mode = bits.tree(&[-4, 2, 4, 6, 0, -2, -3, -1], &[145, 156, 163, 128])?;
        let small = mode == SUBBLOCK;
        let mut luma = [mode; 16];

        if small {
            const TREE: [i8; 18] = [
                0, 2, -1, 4, -2, 6, 8, 12, -3, 10, -5, -6, -4, 14, -7, 16, -8, -9,
            ];

            for (row, left) in luma.as_chunks_mut::<4>().0.iter_mut().zip(left) {
                for (mode, top) in row.iter_mut().zip(&mut *top) {
                    *mode = bits.tree(&TREE, &mode_table::BLOCK_MODE[*top * 10 + *left])?;
                    *left = *mode;
                    *top = *mode;
                }
            }
        } else {
            top.fill(mode);
            left.fill(mode);
        }

        let chroma = bits.tree(&[0, 2, -2, 4, -3, -1], &[142, 114, 183])?;
        Ok(Self {
            segment,
            skip,
            small,
            luma,
            chroma,
        })
    }
}
