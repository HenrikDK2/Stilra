//! PNG row filters with a per-row adaptive choice.

const FILTER_NONE: u8 = 0;
const FILTER_SUB: u8 = 1;
const FILTER_UP: u8 = 2;
const FILTER_AVERAGE: u8 = 3;
const FILTER_PAETH: u8 = 4;

/// Scratch rows for the candidate filters of one row.
pub(super) struct Candidates {
    sub: Vec<u8>,
    up: Vec<u8>,
    average: Vec<u8>,
    paeth: Vec<u8>,
}

impl Candidates {
    pub(super) fn new(stride: usize) -> Self {
        Self {
            sub: vec![0; stride],
            up: vec![0; stride],
            average: vec![0; stride],
            paeth: vec![0; stride],
        }
    }

    /// Appends the filter type byte and the best filtered form of `raw` to
    /// `output`. `above` is the previous raw row, zeros for the first row.
    ///
    /// The best filter minimizes the sum of absolute filtered byte values
    /// (bytes read as signed), the usual heuristic for compressible output.
    pub(super) fn filter_row(
        &mut self,
        bytes_per_pixel: usize,
        raw: &[u8],
        above: &[u8],
        output: &mut Vec<u8>,
    ) {
        // Up scores zero for identical rows. Earlier filters can tie
        // only on an all-zero row, where None wins over Sub and Up.
        if raw == above {
            let kind = if raw.iter().all(|&byte| byte == 0) {
                FILTER_NONE
            } else {
                FILTER_UP
            };
            output.push(kind);
            output.resize(output.len() + raw.len(), 0);
            return;
        }

        let prefix = bytes_per_pixel.min(raw.len());
        let above = &above[..raw.len()];
        self.sub[..prefix].copy_from_slice(&raw[..prefix]);

        // With no left neighbors, Paeth predicts the byte above.
        for index in 0..prefix {
            let value = raw[index];
            let up = above[index];
            self.up[index] = value.wrapping_sub(up);
            self.average[index] = value.wrapping_sub(up / 2);
            self.paeth[index] = self.up[index];
        }

        let body_len = raw.len() - prefix;
        let sub = &mut self.sub[prefix..raw.len()];
        let up = &mut self.up[prefix..raw.len()];
        let average = &mut self.average[prefix..raw.len()];
        let paeth_row = &mut self.paeth[prefix..raw.len()];
        let left_bytes = &raw[..body_len];
        let upper_left_bytes = &above[..body_len];
        let current = &raw[prefix..];
        let upper_bytes = &above[prefix..];

        for index in 0..body_len {
            let value = current[index];
            let upper = upper_bytes[index];
            let left = left_bytes[index];
            let upper_left = upper_left_bytes[index];

            sub[index] = value.wrapping_sub(left);
            up[index] = value.wrapping_sub(upper);
            average[index] = value.wrapping_sub(((u16::from(left) + u16::from(upper)) / 2) as u8);
            paeth_row[index] = value.wrapping_sub(paeth(left, upper, upper_left));
        }

        let choices: [(u8, &[u8]); 5] = [
            (FILTER_NONE, raw),
            (FILTER_SUB, &self.sub),
            (FILTER_UP, &self.up),
            (FILTER_AVERAGE, &self.average),
            (FILTER_PAETH, &self.paeth),
        ];

        let (kind, row) = choices
            .into_iter()
            .min_by_key(|(_, row)| magnitude(row))
            .expect("five choices");

        output.push(kind);
        output.extend_from_slice(row);
    }
}

/// Sum of absolute values of `row` read as signed bytes.
fn magnitude(row: &[u8]) -> u64 {
    // Each signed byte contributes at most 128. Groups of 256 fit in
    // u16, letting the compiler sum more bytes per vector instruction.
    row.chunks(256)
        .map(|group| {
            let sum: u16 = group
                .iter()
                .map(|&byte| u16::from((byte as i8).unsigned_abs()))
                .sum();
            u64::from(sum)
        })
        .sum()
}

fn paeth(left: u8, up: u8, upper_left: u8) -> u8 {
    let estimate = i16::from(left) + i16::from(up) - i16::from(upper_left);
    let left_distance = (estimate - i16::from(left)).abs();
    let up_distance = (estimate - i16::from(up)).abs();
    let corner_distance = (estimate - i16::from(upper_left)).abs();

    if left_distance <= up_distance && left_distance <= corner_distance {
        left
    } else if up_distance <= corner_distance {
        up
    } else {
        upper_left
    }
}

pub(super) fn residuals(value: u8, left: u8, above: u8, corner: u8) -> [u8; 5] {
    [
        0,
        left,
        above,
        ((u16::from(left) + u16::from(above)) / 2) as u8,
        paeth(left, above, corner),
    ]
    .map(|p| value.wrapping_sub(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_scanlines_keep_the_first_zero_score_filter() {
        let mut candidates = Candidates::new(6);
        for (row, kind) in [([0; 6], FILTER_NONE), ([0, 0, 0, 0, 0, 1], FILTER_UP)] {
            let mut output = Vec::new();
            candidates.filter_row(3, &row, &row, &mut output);
            assert_eq!(output, [kind, 0, 0, 0, 0, 0, 0]);
        }
    }

    #[test]
    fn signed_row_scores_include_every_minus_128_byte() {
        for len in [255, 256, 257, 511, 512, 513, 15_360] {
            assert_eq!(magnitude(&vec![128; len]), 128 * len as u64);
        }
    }
}
