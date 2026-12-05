//! `A2B0` device-to-PCS tables: `mft1`, `mft2` and `mAB `, three channels in and out.

use super::PCS_WHITE;
use super::bytes::{Bytes, IccError};
use super::curve::Trc;

const CHANNELS: usize = 3;

/// Largest CLUT accepted, in nodes.
const MAX_NODES: usize = 1 << 22;

/// How the table's output codes map to PCS values.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Encoding {
    /// `mft2` Lab and XYZ use the legacy 16-bit encodings.
    Legacy16,
    /// 8-bit and v4 encodings.
    Standard,
}

/// Device-to-PCS pipeline: A curves, CLUT, M curves, matrix, B curves.
pub(super) struct Lut {
    a_curves: Vec<Trc>,
    clut: Option<Clut>,
    m_curves: Vec<Trc>,
    matrix: Option<([[f32; 3]; 3], [f32; 3])>,
    b_curves: Vec<Trc>,
    lab: bool,
    encoding: Encoding,
}

/// Output values normalized to 0..=1 at each grid node.
struct Clut {
    grid: [usize; CHANNELS],
    nodes: Vec<f32>,
}

impl Lut {
    /// Parses the `A2B0` tag; `lab` is true when the profile PCS is Lab.
    pub(super) fn parse(tag: Bytes<'_>, lab: bool) -> Result<Self, IccError> {
        if tag.u8(8)? as usize != CHANNELS || tag.u8(9)? as usize != CHANNELS {
            return Err(IccError("table is not RGB to three channels"));
        }

        match tag.slice(0, 4)? {
            b"mft1" => Self::parse_mft(tag, lab, false),
            b"mft2" => Self::parse_mft(tag, lab, true),
            b"mAB " => Self::parse_mab(tag, lab),
            _ => Err(IccError("unknown table type")),
        }
    }

    fn parse_mft(tag: Bytes<'_>, lab: bool, wide: bool) -> Result<Self, IccError> {
        let side = tag.u8(10)? as usize;

        let (entries_in, entries_out, mut at) = if wide {
            (tag.u16(48)? as usize, tag.u16(50)? as usize, 52)
        } else {
            (256, 256, 48)
        };

        if side < 2 || entries_in < 2 || entries_out < 2 {
            return Err(IccError("table too small"));
        }

        let sample_size = if wide { 2 } else { 1 };
        let sample = |at: usize| -> Result<f32, IccError> {
            if wide {
                Ok(f32::from(tag.u16(at)?) / 65535.)
            } else {
                Ok(f32::from(tag.u8(at)?) / 255.)
            }
        };

        let read_tables = |entries: usize, at: &mut usize| {
            (0..CHANNELS)
                .map(|_| {
                    let table = (0..entries)
                        .map(|index| sample(*at + index * sample_size))
                        .collect::<Result<_, _>>()?;
                    *at += entries * sample_size;

                    Ok(Trc::Table(table))
                })
                .collect::<Result<Vec<_>, IccError>>()
        };

        let a_curves = read_tables(entries_in, &mut at)?;
        let nodes_count = side.pow(CHANNELS as u32) * CHANNELS;

        if nodes_count > MAX_NODES {
            return Err(IccError("table too large"));
        }

        let nodes = (0..nodes_count)
            .map(|index| sample(at + index * sample_size))
            .collect::<Result<_, _>>()?;
        at += nodes_count * sample_size;
        let b_curves = read_tables(entries_out, &mut at)?;

        Ok(Self {
            a_curves,
            clut: Some(Clut {
                grid: [side; CHANNELS],
                nodes,
            }),
            m_curves: Vec::new(),
            matrix: None,
            b_curves,
            lab,
            encoding: if wide {
                Encoding::Legacy16
            } else {
                Encoding::Standard
            },
        })
    }

    fn parse_mab(tag: Bytes<'_>, lab: bool) -> Result<Self, IccError> {
        let offset = |at| tag.u32(at).map(|value| value as usize);
        let curves = |at: usize| -> Result<Vec<Trc>, IccError> {
            if at == 0 {
                return Ok(Vec::new());
            }

            let mut position = at;

            (0..CHANNELS)
                .map(|_| {
                    let (curve, size) =
                        Trc::parse(tag.sub(position, tag.len().saturating_sub(position))?)?;
                    position += size;

                    Ok(curve)
                })
                .collect()
        };

        let matrix = match offset(16)? {
            0 => None,
            at => Some((
                [tag.xyz(at)?, tag.xyz(at + 12)?, tag.xyz(at + 24)?],
                tag.xyz(at + 36)?,
            )),
        };

        let clut = match offset(24)? {
            0 => None,
            at => Some(parse_mab_clut(tag, at)?),
        };

        Ok(Self {
            a_curves: curves(offset(28)?)?,
            clut,
            m_curves: curves(offset(20)?)?,
            matrix,
            b_curves: curves(offset(12)?)?,
            lab,
            encoding: Encoding::Standard,
        })
    }

    /// PCS XYZ (D50) shown by the display for `device` RGB in 0..=1.
    pub(super) fn to_xyz(&self, device: [f32; 3]) -> [f32; 3] {
        let mut values = apply_curves(&self.a_curves, device);

        if let Some(clut) = &self.clut {
            values = clut.sample(values);
        }

        values = apply_curves(&self.m_curves, values);

        if let Some((matrix, offsets)) = &self.matrix {
            values = std::array::from_fn(|row| {
                let [a, b, c] = matrix[row];

                a * values[0] + b * values[1] + c * values[2] + offsets[row]
            });
        }

        values = apply_curves(&self.b_curves, values);

        self.pcs_to_xyz(values)
    }

    fn pcs_to_xyz(&self, [first, second, third]: [f32; 3]) -> [f32; 3] {
        if !self.lab {
            // u1Fixed15: code 0xFFFF is 1 + 32767/32768.
            return [first, second, third].map(|value| value * 65535. / 32768.);
        }

        let (lightness, a, b) = match self.encoding {
            Encoding::Legacy16 => (
                first * 65535. / 65280. * 100.,
                second * 65535. / 256. - 128.,
                third * 65535. / 256. - 128.,
            ),
            Encoding::Standard => (first * 100., second * 255. - 128., third * 255. - 128.),
        };

        let fy = (lightness + 16.) / 116.;
        let inverse = |t: f32| {
            if t > 6. / 29. {
                t * t * t
            } else {
                3. * (6. / 29.) * (6. / 29.) * (t - 4. / 29.)
            }
        };

        [
            PCS_WHITE[0] * inverse(fy + a / 500.),
            PCS_WHITE[1] * inverse(fy),
            PCS_WHITE[2] * inverse(fy - b / 200.),
        ]
    }
}

/// Applies one curve per channel; an empty list leaves the values alone.
fn apply_curves(curves: &[Trc], values: [f32; 3]) -> [f32; 3] {
    if curves.is_empty() {
        return values;
    }

    std::array::from_fn(|channel| curves[channel].eval(values[channel]))
}

fn parse_mab_clut(tag: Bytes<'_>, at: usize) -> Result<Clut, IccError> {
    let grid = [tag.u8(at)?, tag.u8(at + 1)?, tag.u8(at + 2)?].map(usize::from);
    let precision = tag.u8(at + 16)? as usize;

    if grid.iter().any(|&side| side < 2) || !(1..=2).contains(&precision) {
        return Err(IccError("unsupported CLUT"));
    }

    let nodes_count = grid.iter().product::<usize>() * CHANNELS;

    if nodes_count > MAX_NODES {
        return Err(IccError("table too large"));
    }

    let nodes = (0..nodes_count)
        .map(|index| {
            let position = at + 20 + index * precision;

            if precision == 2 {
                tag.u16(position).map(|value| f32::from(value) / 65535.)
            } else {
                tag.u8(position).map(|value| f32::from(value) / 255.)
            }
        })
        .collect::<Result<_, _>>()?;

    Ok(Clut { grid, nodes })
}

impl Clut {
    /// Trilinear interpolation; the first input channel varies slowest.
    fn sample(&self, input: [f32; 3]) -> [f32; 3] {
        let position: [f32; 3] =
            std::array::from_fn(|axis| input[axis].clamp(0., 1.) * (self.grid[axis] - 1) as f32);
        let low: [usize; 3] =
            std::array::from_fn(|axis| (position[axis].floor() as usize).min(self.grid[axis] - 2));
        let fraction: [f32; 3] = std::array::from_fn(|axis| position[axis] - low[axis] as f32);

        let mut result = [0.; 3];

        for corner in 0..8usize {
            let mut weight = 1.;
            let mut index = 0;

            for axis in 0..CHANNELS {
                let high = corner >> (CHANNELS - 1 - axis) & 1;
                weight *= if high == 1 {
                    fraction[axis]
                } else {
                    1. - fraction[axis]
                };
                index = index * self.grid[axis] + low[axis] + high;
            }

            for (channel, value) in result.iter_mut().enumerate() {
                *value += weight * self.nodes[index * CHANNELS + channel];
            }
        }

        result
    }
}
