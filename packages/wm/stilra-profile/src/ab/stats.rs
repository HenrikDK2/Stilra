//! `statistics.fmean` and `statistics.stdev` with Python 3.13's exact results: `fsum` is the
//! correctly rounded sum, `stdev` the correctly rounded root of the exact sample variance.

use super::big::{Big, isqrt, ldexp};
use crate::json::Value;

/// `±mantissa * 2^exponent` of a finite number.
fn dyadic(value: f64) -> (bool, u64, i32) {
    let bits = value.to_bits();
    let negative = bits >> 63 != 0;
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1 << 52) - 1);

    if exponent == 0 {
        (negative, fraction, -1074)
    } else {
        (negative, fraction | (1 << 52), exponent - 1075)
    }
}

/// Exact `±m * 2^e` of an int or float value (`_exact_ratio`).
fn exact(value: &Value) -> (bool, u128, i32) {
    match value {
        Value::Int(number) => (*number < 0, u128::from(number.unsigned_abs()), 0),
        Value::Big(number) => (*number < 0, number.unsigned_abs(), 0),
        other => {
            let (negative, mantissa, exponent) = dyadic(other.f());
            (negative, u128::from(mantissa), exponent)
        }
    }
}

/// Values as `a_i * 2^base` with integer `a_i` (split by sign).
fn scaled(values: &[(bool, u128, i32)]) -> (Vec<(bool, Big)>, i32) {
    let base = values
        .iter()
        .map(|(_, _, exponent)| *exponent)
        .min()
        .unwrap_or(0);
    let scaled = values
        .iter()
        .map(|(negative, mantissa, exponent)| {
            (
                *negative,
                Big::from_u128(*mantissa).shl((exponent - base) as u32),
            )
        })
        .collect();

    (scaled, base)
}

/// `(|Σa|, Σa < 0)`.
fn signed_sum(values: &[(bool, Big)]) -> (Big, bool) {
    let (mut positive, mut negative) = (Big::default(), Big::default());

    for (is_negative, value) in values {
        if *is_negative {
            negative = negative.add(value)
        } else {
            positive = positive.add(value)
        }
    }

    if positive >= negative {
        (positive.sub(&negative), false)
    } else {
        (negative.sub(&positive), true)
    }
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|value| value.is_finite())
}

/// `math.fsum(values)`.
fn fsum(values: &[f64]) -> f64 {
    if !finite(values) {
        return values.iter().sum();
    }

    let exact: Vec<(bool, u128, i32)> = values
        .iter()
        .map(|value| {
            let (negative, mantissa, exponent) = dyadic(*value);
            (negative, u128::from(mantissa), exponent)
        })
        .collect();
    let (scaled, base) = scaled(&exact);
    let (total, negative) = signed_sum(&scaled);
    let magnitude = total.to_f64(base);

    if negative { -magnitude } else { magnitude }
}

/// `statistics.fmean(values)`.
pub fn fmean(values: &[Value]) -> f64 {
    let floats: Vec<f64> = values.iter().map(Value::f).collect();
    fsum(&floats) / floats.len() as f64
}

/// `statistics.stdev(values)` for at least two values.
pub fn stdev(values: &[Value]) -> f64 {
    let floats: Vec<f64> = values.iter().map(Value::f).collect();

    if !finite(&floats) {
        return f64::NAN;
    }

    let count = values.len() as u64;
    let (scaled, base) = scaled(&values.iter().map(exact).collect::<Vec<_>>());
    let (sum, _) = signed_sum(&scaled);
    let squares = scaled.iter().fold(Big::default(), |total, (_, value)| {
        total.add(&value.mul(value))
    });
    // Sample variance = numerator * 2^(2 base) / (n (n - 1)).
    let numerator = squares
        .mul(&Big::from_u128(u128::from(count)))
        .sub(&sum.mul(&sum));
    let denominator = count * (count - 1);

    if numerator.is_zero() {
        return 0.0;
    }

    // Q = floor(numerator * 4^shift / denominator) with about 112 bits, so its root has 56.
    let length = numerator.bits() as i32 - (64 - denominator.leading_zeros()) as i32;
    let shift = (112 - length).div_euclid(2) + 1;

    let (shifted, lost) = if shift >= 0 {
        (numerator.shl(2 * shift as u32), false)
    } else {
        numerator.shr((-2 * shift) as u32)
    };
    let (quotient, remainder) = shifted.div_small(denominator);
    let quotient = quotient.to_u128().expect("about 114 bits");
    let root = isqrt(quotient);
    let inexact = lost || remainder != 0 || root * root != quotient;
    // Round to odd, then the cast rounds to the nearest float.
    let root = root | u128::from(inexact);

    ldexp(root as f64, base - shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_statistics_values() {
        let values: Vec<Value> = [0.1, 0.2, 0.3].into_iter().map(Value::from).collect();
        // statistics.fmean([0.1, 0.2, 0.3]) == 0.19999999999999998;
        // statistics.stdev(...) == 0.09999999999999999
        assert_eq!(fmean(&values), 0.19999999999999998);
        assert_eq!(stdev(&values), 0.09999999999999999);
        let ints: Vec<Value> = [10_000_000, 10_000_003, 9_999_998]
            .into_iter()
            .map(Value::from)
            .collect();
        assert_eq!(stdev(&ints), 2.516611478423583);
        let equal: Vec<Value> = [5, 5].into_iter().map(Value::from).collect();
        assert_eq!(stdev(&equal), 0.0);
    }
}
