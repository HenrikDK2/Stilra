//! A minimal unsigned big integer: just enough exact arithmetic for Python's `statistics`
//! (`fsum`, `stdev`) on dyadic rationals.

use std::cmp::Ordering;

/// Little-endian 64-bit limbs, no trailing zero limbs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Big(Vec<u64>);

impl Big {
    pub fn from_u128(value: u128) -> Self {
        Self(vec![value as u64, (value >> 64) as u64]).trimmed()
    }

    fn trimmed(mut self) -> Self {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }

        self
    }

    pub fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    pub fn bits(&self) -> u32 {
        self.0.last().map_or(0, |top| {
            (self.0.len() as u32 - 1) * 64 + (64 - top.leading_zeros())
        })
    }

    pub fn shl(&self, shift: u32) -> Self {
        let (limbs, bits) = ((shift / 64) as usize, shift % 64);
        let mut out = vec![0; limbs];
        let mut carry = 0;

        for limb in &self.0 {
            out.push((limb << bits) | carry);
            carry = if bits == 0 { 0 } else { limb >> (64 - bits) };
        }

        out.push(carry);

        Self(out).trimmed()
    }

    /// `(self >> shift, any shifted-out bit was set)`.
    pub fn shr(&self, shift: u32) -> (Self, bool) {
        let (limbs, bits) = ((shift / 64) as usize, shift % 64);

        if limbs >= self.0.len() {
            return (Self::default(), !self.is_zero());
        }

        let lost = self.0[..limbs].iter().any(|limb| *limb != 0)
            || (bits != 0 && self.0[limbs] << (64 - bits) != 0);
        let rest = &self.0[limbs..];
        let out = (0..rest.len())
            .map(|index| {
                let high = if bits == 0 {
                    0
                } else {
                    rest.get(index + 1).map_or(0, |next| next << (64 - bits))
                };
                (rest[index] >> bits) | high
            })
            .collect();

        (Self(out).trimmed(), lost)
    }

    pub fn add(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.0.len().max(other.0.len()) + 1);
        let mut carry = 0u128;

        for index in 0..self.0.len().max(other.0.len()) {
            let sum = u128::from(*self.0.get(index).unwrap_or(&0))
                + u128::from(*other.0.get(index).unwrap_or(&0))
                + carry;
            out.push(sum as u64);
            carry = sum >> 64;
        }

        out.push(carry as u64);

        Self(out).trimmed()
    }

    /// `self - other`; requires `self >= other`.
    pub fn sub(&self, other: &Self) -> Self {
        let mut out = Vec::with_capacity(self.0.len());
        let mut borrow = 0i128;

        for (index, limb) in self.0.iter().enumerate() {
            let mut difference =
                i128::from(*limb) - i128::from(*other.0.get(index).unwrap_or(&0)) - borrow;
            borrow = i128::from(difference < 0);

            if difference < 0 {
                difference += 1 << 64;
            }

            out.push(difference as u64);
        }

        Self(out).trimmed()
    }

    pub fn mul(&self, other: &Self) -> Self {
        let mut out = vec![0u64; self.0.len() + other.0.len() + 1];

        for (left_index, left) in self.0.iter().enumerate() {
            let mut carry = 0u128;

            for (right_index, right) in other.0.iter().enumerate() {
                let slot = left_index + right_index;
                let product =
                    u128::from(*left) * u128::from(*right) + u128::from(out[slot]) + carry;
                out[slot] = product as u64;
                carry = product >> 64;
            }

            out[left_index + other.0.len()] = carry as u64;
        }

        Self(out).trimmed()
    }

    /// `(self / divisor, self % divisor)` for a nonzero small divisor.
    pub fn div_small(&self, divisor: u64) -> (Self, u64) {
        let mut out = vec![0; self.0.len()];
        let mut remainder = 0u128;

        for index in (0..self.0.len()).rev() {
            let current = (remainder << 64) | u128::from(self.0[index]);
            out[index] = (current / u128::from(divisor)) as u64;
            remainder = current % u128::from(divisor);
        }

        (Self(out).trimmed(), remainder as u64)
    }

    /// The value when it fits 128 bits.
    pub fn to_u128(&self) -> Option<u128> {
        match self.0.as_slice() {
            [] => Some(0),
            [low] => Some(u128::from(*low)),
            [low, high] => Some(u128::from(*low) | (u128::from(*high) << 64)),
            _ => None,
        }
    }

    /// `self * 2^exponent` as the correctly rounded float.
    pub fn to_f64(&self, exponent: i32) -> f64 {
        let bits = self.bits();

        if bits <= 64 {
            return ldexp(self.to_u128().unwrap_or(0) as u64 as f64, exponent);
        }

        let (top, lost) = self.shr(bits - 64);
        // Round to odd below the 53-bit rounding position, then let the cast round to even.
        let top = top.to_u128().unwrap_or(0) as u64 | u64::from(lost);

        ldexp(top as f64, exponent + (bits - 64) as i32)
    }
}

impl PartialOrd for Big {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Big {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }
}

/// `x * 2^exponent`, exact while the result stays normal.
pub fn ldexp(mut value: f64, mut exponent: i32) -> f64 {
    while exponent > 1000 {
        value *= 2f64.powi(1000);
        exponent -= 1000;
    }

    while exponent < -1000 {
        value *= 2f64.powi(-1000);
        exponent += 1000;
    }

    value * 2f64.powi(exponent)
}

/// `math.isqrt` on 128 bits.
pub fn isqrt(value: u128) -> u128 {
    if value < 2 {
        return value;
    }

    let mut root = (value as f64).sqrt() as u128;

    while root.checked_mul(root).is_none_or(|square| square > value) {
        root -= 1;
    }

    while (root + 1)
        .checked_mul(root + 1)
        .is_some_and(|square| square <= value)
    {
        root += 1;
    }

    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic() {
        let big = Big::from_u128(u128::MAX);
        let square = big.mul(&big);
        assert_eq!(square.bits(), 256);
        assert_eq!(
            square.add(&big.shl(1)).add(&Big::from_u128(1)),
            Big::from_u128(1).shl(256)
        );
        assert_eq!(square.sub(&square), Big::default());
        assert_eq!(Big::from_u128(1000).div_small(7), (Big::from_u128(142), 6));
        assert_eq!(Big::from_u128(0b1011).shr(2), (Big::from_u128(0b10), true));
        assert_eq!(Big::from_u128(1).shl(200).to_f64(-200), 1.0);
        assert_eq!(isqrt(u128::MAX), u128::from(u64::MAX));
        assert_eq!(Big::from_u128((1 << 70) + 1).to_f64(0), 2f64.powi(70));
    }
}
