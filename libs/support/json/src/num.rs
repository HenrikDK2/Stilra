//! Python arithmetic and ordering on [`Value`] numbers: `int op int` stays `int`, anything with a
//! float is a float, `/` is always a float. Output keeps `1` versus `1.0` as Python printed it.

use crate::Value;
use std::cmp::Ordering;

fn ints(left: &Value, right: &Value) -> Option<(i128, i128)> {
    match (left, right) {
        (
            Value::Int(_) | Value::Big(_) | Value::Bool(_),
            Value::Int(_) | Value::Big(_) | Value::Bool(_),
        ) => Some((left.as_i128()?, right.as_i128()?)),
        _ => None,
    }
}

/// Python `a + b` on numbers.
pub fn add(left: &Value, right: &Value) -> Value {
    match ints(left, right) {
        Some((a, b)) => Value::from(a + b),
        None => Value::Float(left.f() + right.f()),
    }
}

/// Python `a - b` on numbers.
pub fn sub(left: &Value, right: &Value) -> Value {
    match ints(left, right) {
        Some((a, b)) => Value::from(a - b),
        None => Value::Float(left.f() - right.f()),
    }
}

/// Python `a * b` on numbers.
pub fn mul(left: &Value, right: &Value) -> Value {
    match ints(left, right) {
        Some((a, b)) => Value::from(a * b),
        None => Value::Float(left.f() * right.f()),
    }
}

/// Python `a / b`: always a float.
pub fn div(left: &Value, right: &Value) -> Value {
    Value::Float(left.f() / right.f())
}

/// Python `a // b` on numbers (floor division).
pub fn floordiv(left: &Value, right: &Value) -> Value {
    match ints(left, right) {
        Some((a, b)) if b != 0 => Value::from(a / b - i128::from(a % b != 0 && (a < 0) != (b < 0))),
        _ => Value::Float((left.f() / right.f()).floor()),
    }
}

/// Python `sum(values)`: starts at `int 0`, so an empty or all-int sum is an int.
pub fn sum<'a>(values: impl IntoIterator<Item = &'a Value>) -> Value {
    values
        .into_iter()
        .fold(Value::Int(0), |total, value| add(&total, value))
}

// Compare before rounding the integer. Sort every NaN after positive infinity.
fn float_integer(float: f64, integer: i128) -> Ordering {
    if float.is_nan() || float >= -(i128::MIN as f64) {
        return Ordering::Greater;
    }
    if float < i128::MIN as f64 {
        return Ordering::Less;
    }

    (float as i128)
        .cmp(&integer)
        .then_with(|| float.fract().partial_cmp(&0.0).expect("finite"))
}

/// Python ordering of two values of compatible types (numbers, strings, lists, None last-resort).
pub fn cmp(left: &Value, right: &Value) -> Ordering {
    match (left, right) {
        (Value::Str(a), Value::Str(b)) => a.cmp(b),
        (Value::List(a), Value::List(b)) => {
            for (x, y) in a.iter().zip(b) {
                let order = cmp(x, y);

                if order != Ordering::Equal {
                    return order;
                }
            }

            a.len().cmp(&b.len())
        }
        _ => match ints(left, right) {
            Some((a, b)) => a.cmp(&b),
            None => match (left, right) {
                (Value::Float(a), Value::Float(b)) => a
                    .partial_cmp(b)
                    .unwrap_or_else(|| a.is_nan().cmp(&b.is_nan())),
                (Value::Float(a), _) => float_integer(*a, right.as_i128().unwrap_or(0)),
                (_, Value::Float(b)) => float_integer(*b, left.as_i128().unwrap_or(0)).reverse(),
                _ => left
                    .as_i128()
                    .unwrap_or(0)
                    .cmp(&right.as_i128().unwrap_or(0)),
            },
        },
    }
}

/// Python `max(values)`: the first maximal element.
pub fn max<'a>(values: impl IntoIterator<Item = &'a Value>) -> Option<&'a Value> {
    values.into_iter().fold(None, |best, value| match best {
        Some(current) if cmp(value, current) != Ordering::Greater => Some(current),
        _ => Some(value),
    })
}

/// Python `min(values)`: the first minimal element.
pub fn min<'a>(values: impl IntoIterator<Item = &'a Value>) -> Option<&'a Value> {
    values.into_iter().fold(None, |best, value| match best {
        Some(current) if cmp(value, current) != Ordering::Less => Some(current),
        _ => Some(value),
    })
}

/// Python `a >= b` style comparison for numbers.
pub fn ge(left: &Value, right: &Value) -> bool {
    cmp(left, right) != Ordering::Less
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_number_types_survive_arithmetic() {
        assert_eq!(add(&Value::Int(1), &Value::Int(2)), Value::Int(3));
        assert_eq!(add(&Value::Int(1), &Value::Float(2.0)), Value::Float(3.0));
        assert_eq!(div(&Value::Int(4), &Value::Int(2)), Value::Float(2.0));
        assert_eq!(floordiv(&Value::Int(-7), &Value::Int(2)), Value::Int(-4));
        assert_eq!(sum(&[]), Value::Int(0));
        let values = [Value::Int(3), Value::Float(3.0), Value::Int(1)];
        assert_eq!(max(&values), Some(&Value::Int(3)));
    }
}
