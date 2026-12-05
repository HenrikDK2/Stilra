//! Three-channel ICC device/PCS transform tables.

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
    Legacy8,
}

/// Device/PCS pipeline. Curve names follow the mAB/mBA layout.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Lut {
    a_curves: Vec<Trc>,
    clut: Option<Clut>,
    m_curves: Vec<Trc>,
    matrix: Option<([[f32; 3]; 3], [f32; 3])>,
    b_curves: Vec<Trc>,
    reverse: bool,
    legacy: bool,
    lab: bool,
    encoding: Encoding,
}

/// Output values normalized to 0..=1 at each grid node.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Clut {
    pub(super) grid: [usize; CHANNELS],
    pub(super) nodes: Vec<f32>,
}

impl Lut {
    /// Parses the `A2B0` tag; `lab` is true when the profile PCS is Lab.
    pub(super) fn parse(tag: Bytes<'_>, lab: bool, reverse: bool) -> Result<Self, IccError> {
        if tag.u8(8)? as usize != CHANNELS || tag.u8(9)? as usize != CHANNELS {
            return Err(IccError("table is not RGB to three channels"));
        }

        match (tag.slice(0, 4)?, reverse) {
            (b"mft1", _) => Self::parse_mft(tag, lab, false, reverse),
            (b"mft2", _) => Self::parse_mft(tag, lab, true, reverse),
            (b"mAB ", false) | (b"mBA ", true) => Self::parse_mab(tag, lab, reverse),
            _ => Err(IccError("unknown table type")),
        }
    }

    fn parse_mft(tag: Bytes<'_>, lab: bool, wide: bool, reverse: bool) -> Result<Self, IccError> {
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
            matrix: if reverse && !lab {
                Some(([tag.xyz(12)?, tag.xyz(24)?, tag.xyz(36)?], [0.; 3]))
            } else {
                None
            },
            b_curves,
            reverse,
            legacy: true,
            lab,
            encoding: if wide {
                Encoding::Legacy16
            } else {
                Encoding::Legacy8
            },
        })
    }

    fn parse_mab(tag: Bytes<'_>, lab: bool, reverse: bool) -> Result<Self, IccError> {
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
            reverse,
            legacy: false,
            lab,
            encoding: Encoding::Standard,
        })
    }

    /// PCS XYZ (D50) shown by the display for `device` RGB in 0..=1.
    pub(super) fn to_xyz(&self, device: [f32; 3]) -> [f32; 3] {
        self.pcs_to_xyz(self.run(device))
    }

    pub(super) fn to_device(&self, xyz: [f32; 3]) -> [f32; 3] {
        self.run(self.encode_xyz(xyz))
            .map(|value| value.clamp(0., 1.))
    }

    fn run(&self, input: [f32; 3]) -> [f32; 3] {
        if self.legacy {
            let input = apply_curves(&self.a_curves, self.apply_matrix(input));
            return apply_curves(&self.b_curves, self.sample(input));
        }

        if self.reverse {
            let values = self.apply_matrix(apply_curves(&self.b_curves, input));
            return apply_curves(
                &self.a_curves,
                self.sample(apply_curves(&self.m_curves, values)),
            );
        }

        let values = self.sample(apply_curves(&self.a_curves, input));

        apply_curves(
            &self.b_curves,
            self.apply_matrix(apply_curves(&self.m_curves, values)),
        )
    }

    fn sample(&self, values: [f32; 3]) -> [f32; 3] {
        self.clut
            .as_ref()
            .map_or(values, |clut| clut.sample(values))
    }

    fn apply_matrix(&self, values: [f32; 3]) -> [f32; 3] {
        self.matrix.map_or(values, |(matrix, offsets)| {
            std::array::from_fn(|row| crate::matrix::dot(matrix[row], values) + offsets[row])
        })
    }

    fn xyz_scale(&self) -> f32 {
        match self.encoding {
            Encoding::Legacy8 => 255. / 128.,
            _ => 65535. / 32768.,
        }
    }

    fn encode_xyz(&self, xyz: [f32; 3]) -> [f32; 3] {
        if !self.lab {
            return xyz.map(|value| (value / self.xyz_scale()).clamp(0., 1.));
        }

        let [fx, fy, fz] = std::array::from_fn(|axis| {
            let ratio = xyz[axis] / PCS_WHITE[axis];

            if ratio > (6_f32 / 29.).powi(3) {
                ratio.cbrt()
            } else {
                ratio / (3. * (6_f32 / 29.).powi(2)) + 4. / 29.
            }
        });
        let lightness = (116. * fy - 16.) / 100.;
        let a = 500. * (fx - fy) + 128.;
        let b = 200. * (fy - fz) + 128.;

        let values = match self.encoding {
            Encoding::Legacy16 => [
                lightness * 65280. / 65535.,
                a * 256. / 65535.,
                b * 256. / 65535.,
            ],
            _ => [lightness, a / 255., b / 255.],
        };

        values.map(|value| value.clamp(0., 1.))
    }

    fn pcs_to_xyz(&self, [first, second, third]: [f32; 3]) -> [f32; 3] {
        if !self.lab {
            // u1Fixed15: code 0xFFFF is 1 + 32767/32768.
            return [first, second, third].map(|value| value * self.xyz_scale());
        }

        let (lightness, a, b) = match self.encoding {
            Encoding::Legacy16 => (
                first * 65535. / 65280. * 100.,
                second * 65535. / 256. - 128.,
                third * 65535. / 256. - 128.,
            ),
            _ => (first * 100., second * 255. - 128., third * 255. - 128.),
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
    pub(super) fn sample(&self, input: [f32; 3]) -> [f32; 3] {
        let position: [f32; 3] =
            std::array::from_fn(|axis| input[axis].clamp(0., 1.) * (self.grid[axis] - 1) as f32);
        let low: [usize; 3] =
            std::array::from_fn(|axis| (position[axis].floor() as usize).min(self.grid[axis] - 2));
        let fraction: [f32; 3] = std::array::from_fn(|axis| position[axis] - low[axis] as f32);

        let [red, green, blue] = fraction;
        let row = self.grid[2] * CHANNELS;
        let plane = self.grid[1] * row;
        let start = low[0] * plane + low[1] * row + low[2] * CHANNELS;
        let lerp = |low, high, amount| low + (high - low) * amount;
        let along_blue = |index| lerp(self.nodes[index], self.nodes[index + CHANNELS], blue);
        let along_green = |index| lerp(along_blue(index), along_blue(index + row), green);

        std::array::from_fn(|channel| {
            let index = start + channel;
            lerp(along_green(index), along_green(index + plane), red)
        })
    }
}
