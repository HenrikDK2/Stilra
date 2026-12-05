use super::{
    Bool, Error,
    headers::{Header, Modes, Probabilities},
};

const BANDS: [usize; 16] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7];
const ZIGZAG: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
const CATEGORIES: [&[u8]; 6] = [
    &[159],
    &[165, 145],
    &[173, 148, 140],
    &[176, 155, 140, 135],
    &[180, 157, 141, 134, 130],
    &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129],
];
const BASE: [i32; 6] = [5, 7, 11, 19, 35, 67];

#[derive(Clone, Copy, Default)]
pub(super) struct Context {
    y: [bool; 4],
    chroma_blue: [bool; 2],
    chroma_red: [bool; 2],
    y2: bool,
}

pub(super) struct Residual {
    pub y: [[i32; 16]; 16],
    pub chroma_blue: [[i32; 16]; 4],
    pub chroma_red: [[i32; 16]; 4],
    pub nonzero: bool,
}

impl Residual {
    pub(super) fn read(
        bits: &mut Bool<'_>,
        header: &Header,
        modes: &Modes,
        top: &mut Context,
        left: &mut Context,
    ) -> Result<Self, Error> {
        let mut residual = Self {
            y: [[0; 16]; 16],
            chroma_blue: [[0; 16]; 4],
            chroma_red: [[0; 16]; 4],
            nonzero: false,
        };

        if modes.skip {
            *top = Context {
                y2: modes.small && top.y2,
                ..Context::default()
            };
            *left = Context {
                y2: modes.small && left.y2,
                ..Context::default()
            };
            return Ok(residual);
        }

        let quant = header.quantizers[modes.segment];
        let mut coefficients = Coefficients {
            bits,
            probabilities: &header.coefficients,
            kind: 1,
            quant: quant.y2,
            first: 0,
        };

        if !modes.small {
            let mut dc = [0; 16];
            let any = coefficients.block(&mut dc, top.y2, left.y2)?;
            top.y2 = any;
            left.y2 = any;

            if any {
                let dc = transform(dc, walsh);

                for (block, dc) in residual.y.iter_mut().zip(dc) {
                    block[0] = i32::from(((dc + 3) >> 3) as i16);
                }
            }
        }

        coefficients.kind = if modes.small { 3 } else { 0 };
        coefficients.first = usize::from(!modes.small);
        coefficients.quant = quant.y;
        residual.nonzero = coefficients.plane(&mut residual.y, &mut top.y, &mut left.y)?;
        residual.nonzero |= residual.y.iter().any(|block| block[0] != 0);
        coefficients.kind = 2;
        coefficients.first = 0;
        coefficients.quant = quant.uv;
        residual.nonzero |= coefficients.plane(
            &mut residual.chroma_blue,
            &mut top.chroma_blue,
            &mut left.chroma_blue,
        )?;
        residual.nonzero |= coefficients.plane(
            &mut residual.chroma_red,
            &mut top.chroma_red,
            &mut left.chroma_red,
        )?;
        Ok(residual)
    }
}

struct Coefficients<'a, 'b> {
    bits: &'a mut Bool<'b>,
    probabilities: &'a Probabilities,
    kind: usize,
    quant: [i32; 2],
    first: usize,
}

impl Coefficients<'_, '_> {
    fn plane(
        &mut self,
        blocks: &mut [[i32; 16]],
        top: &mut [bool],
        left: &mut [bool],
    ) -> Result<bool, Error> {
        let mut any = false;

        for (row, left) in blocks.chunks_exact_mut(top.len()).zip(left) {
            for (block, top) in row.iter_mut().zip(&mut *top) {
                let nonzero = self.block(block, *top, *left)?;
                *top = nonzero;
                *left = nonzero;
                any |= nonzero;
            }
        }

        Ok(any)
    }

    fn block(&mut self, out: &mut [i32; 16], top: bool, left: bool) -> Result<bool, Error> {
        let mut context = usize::from(top) + usize::from(left);
        let mut previous_zero = false;

        for index in self.first..16 {
            let p = &self.probabilities[(self.kind * 8 + BANDS[index]) * 3 + context];

            if !previous_zero && !self.bits.bit(p[0])? {
                return Ok(index > self.first);
            }

            if !self.bits.bit(p[1])? {
                previous_zero = true;
                context = 0;
                continue;
            }

            let magnitude = if self.bits.bit(p[2])? {
                magnitude(self.bits, p)?
            } else {
                1
            };

            let signed = if self.bits.flag()? {
                -magnitude
            } else {
                magnitude
            };
            out[ZIGZAG[index]] = i32::from((signed * self.quant[usize::from(index != 0)]) as i16);
            previous_zero = false;
            context = if magnitude == 1 { 1 } else { 2 };
        }

        Ok(true)
    }
}

fn magnitude(bits: &mut Bool<'_>, probabilities: &[u8; 11]) -> Result<i32, Error> {
    if !bits.bit(probabilities[3])? {
        return if bits.bit(probabilities[4])? {
            Ok(3 + i32::from(bits.bit(probabilities[5])?))
        } else {
            Ok(2)
        };
    }

    let category = if !bits.bit(probabilities[6])? {
        usize::from(bits.bit(probabilities[7])?)
    } else {
        let high = usize::from(bits.bit(probabilities[8])?);
        2 + high * 2 + usize::from(bits.bit(probabilities[9 + high])?)
    };

    let mut extra = 0;

    for &probability in CATEGORIES[category] {
        extra = 2 * extra + i32::from(bits.bit(probability)?);
    }

    Ok(BASE[category] + extra)
}

pub(super) fn inverse_dct(block: [i32; 16]) -> [i32; 16] {
    transform(block, |[a, b, c, d]| {
        let multiply = |value: i32, factor: i64| ((i64::from(value) * factor) >> 16) as i32;
        let even_sum = a + c;
        let even_diff = a - c;
        let odd_sum = b + multiply(b, 20091) + multiply(d, 35468);
        let odd_diff = multiply(b, 35468) - d - multiply(d, 20091);
        [
            even_sum + odd_sum,
            even_diff + odd_diff,
            even_diff - odd_diff,
            even_sum - odd_sum,
        ]
    })
    .map(|sample| (sample + 4) >> 3)
}

fn walsh([a, b, c, d]: [i32; 4]) -> [i32; 4] {
    [a + d + b + c, a - d + b - c, a + d - b - c, a - d - b + c]
}

fn transform(input: [i32; 16], pass: impl Fn([i32; 4]) -> [i32; 4]) -> [i32; 16] {
    let mut temporary = [[0; 4]; 4];

    for (col, values) in temporary.iter_mut().enumerate() {
        *values = pass([input[col], input[col + 4], input[col + 8], input[col + 12]]);
    }

    let mut output = [0; 16];

    for (row, values) in output.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        values.copy_from_slice(&pass(temporary.map(|column| column[row])));
    }

    output
}
