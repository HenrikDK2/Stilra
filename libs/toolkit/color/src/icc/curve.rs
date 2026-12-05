//! One-dimensional ICC curves: `curv` tables and gammas, `para` functions.

use super::bytes::{Bytes, IccError};

/// Most table entries accepted in one curve.
const MAX_ENTRIES: u32 = 65_536;

/// Parameters of each `para` function type: g, a, b, c, d, e, f.
const PARAMETRIC_COUNTS: [usize; 5] = [1, 3, 4, 5, 7];

/// A curve from 0..=1 to 0..=1.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Trc {
    Identity,
    Gamma(f32),
    Table(Vec<f32>),
    /// Function type 0 to 4 with its parameters.
    Parametric(u16, [f32; 7]),
}

impl Trc {
    /// Parses a curve at the start of `bytes`; returns it and its padded size.
    pub(super) fn parse(bytes: Bytes<'_>) -> Result<(Self, usize), IccError> {
        match bytes.slice(0, 4)? {
            b"curv" => Self::parse_curv(bytes),
            b"para" => Self::parse_para(bytes),
            _ => Err(IccError("unknown curve type")),
        }
    }

    fn parse_curv(bytes: Bytes<'_>) -> Result<(Self, usize), IccError> {
        let count = bytes.u32(8)?;

        if count > MAX_ENTRIES {
            return Err(IccError("curve too long"));
        }

        let curve = match count {
            0 => Self::Identity,
            1 => Self::Gamma(f32::from(bytes.u16(12)?) / 256.),
            _ => {
                let table = (0..count as usize)
                    .map(|index| bytes.u16(12 + index * 2).map(|v| f32::from(v) / 65535.))
                    .collect::<Result<_, _>>()?;

                Self::Table(table)
            }
        };

        Ok((curve, padded(12 + count as usize * 2)))
    }

    fn parse_para(bytes: Bytes<'_>) -> Result<(Self, usize), IccError> {
        let kind = bytes.u16(8)?;
        let count = *PARAMETRIC_COUNTS
            .get(usize::from(kind))
            .ok_or(IccError("unknown parametric curve"))?;

        let mut params = [0.; 7];

        for (index, param) in params.iter_mut().take(count).enumerate() {
            *param = bytes.s15_16(12 + index * 4)?;
        }

        Ok((Self::Parametric(kind, params), padded(12 + count * 4)))
    }

    pub(super) fn eval(&self, x: f32) -> f32 {
        let x = x.clamp(0., 1.);

        match self {
            Self::Identity => x,
            Self::Gamma(gamma) => x.powf(*gamma),
            Self::Table(table) => {
                let position = x * (table.len() - 1) as f32;
                let low = position.floor() as usize;
                let high = (low + 1).min(table.len() - 1);

                table[low] + (table[high] - table[low]) * (position - low as f32)
            }
            Self::Parametric(kind, params) => parametric(*kind, params, x).clamp(0., 1.),
        }
    }
}

/// ICC parametric function types 0 to 4; `params` is g, a, b, c, d, e, f from the specification.
fn parametric(kind: u16, params: &[f32; 7], x: f32) -> f32 {
    let [gamma, scale, offset, linear, knee, shift, linear_offset] = *params;
    let power = |input: f32| input.max(0.).powf(gamma);

    match kind {
        0 => x.powf(gamma),
        1 if x >= -offset / scale => power(scale * x + offset),
        1 => 0.,
        2 if x >= -offset / scale => power(scale * x + offset) + linear,
        2 => linear,
        3 if x >= knee => power(scale * x + offset),
        3 => linear * x,
        _ if x >= knee => power(scale * x + offset) + shift,
        _ => linear * x + linear_offset,
    }
}

/// Curve elements are padded to four bytes.
fn padded(size: usize) -> usize {
    size.next_multiple_of(4)
}
