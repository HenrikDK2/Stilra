//! Bounded arithmetic for launchers. Expressions have no names or side effects.

/// Evaluate a calculator query. A bare number requires the `=` prefix so it
/// can also be used as a file search.
///
/// ```text
/// assert_eq!(stilra_desktop::arithmetic::calculate("12 * (7 + 3)").as_deref(), Some("120"));
/// ```
pub fn calculate(query: &str) -> Option<String> {
    let query = query.trim();

    if query.len() > 256 {
        return None;
    }

    let (expression, explicit) = query
        .strip_prefix('=')
        .map_or((query, false), |rest| (rest, true));
    let mut parser = Parser {
        rest: expression,
        operation: false,
    };

    let value = parser.expression(0)?.value;

    if parser.peek().is_some() || (!explicit && !parser.operation) {
        return None;
    }

    if value == 0.0 {
        return Some("0".into());
    }

    let rounded = format!("{value:.11e}").parse::<f64>().ok()?;

    if (1e-6..1e12).contains(&rounded.abs()) {
        Some(rounded.to_string())
    } else {
        Some(format!("{rounded:e}"))
    }
}

struct Parser<'a> {
    rest: &'a str,
    operation: bool,
}

struct Number {
    value: f64,
    exact: Option<Decimal>,
}

/// Signed magnitude keeps the full u128 range of literal remainders.
/// Overflow and nonterminating division fall back to finite floating point.
#[derive(Clone, Copy)]
struct Decimal {
    units: u128,
    places: u32,
    negative: bool,
}

impl Decimal {
    fn parse(text: &str) -> Option<Self> {
        let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
        let fraction = fraction.trim_end_matches('0');
        let units = whole
            .bytes()
            .chain(fraction.bytes())
            .try_fold(0u128, |n, digit| {
                n.checked_mul(10)?.checked_add(u128::from(digit - b'0'))
            })?;
        Some(Self {
            units,
            places: fraction.len() as u32,
            negative: false,
        })
    }

    fn scaled(self, places: u32) -> Option<u128> {
        if self.units == 0 {
            return Some(0);
        }
        self.units
            .checked_mul(10u128.checked_pow(places - self.places)?)
    }

    fn apply(self, op: char, other: Self) -> Option<Self> {
        let mut negative = self.negative != other.negative;
        let (mut units, mut places) = match op {
            '*' | '×' => (
                self.units.checked_mul(other.units)?,
                self.places.checked_add(other.places)?,
            ),
            '/' | '÷' => {
                let mut numerator = self.units;
                let mut scale = self.places;
                while scale < other.places || numerator.checked_rem(other.units)? != 0 {
                    numerator = numerator.checked_mul(10)?;
                    scale = scale.checked_add(1)?;
                }
                (numerator.checked_div(other.units)?, scale - other.places)
            }
            '^' if other.places == 0 && !other.negative => {
                let power = u32::try_from(other.units).ok()?;
                negative = self.negative && power % 2 == 1;
                (
                    self.units.checked_pow(power)?,
                    self.places.checked_mul(power)?,
                )
            }
            '+' | '-' | '−' | '%' => {
                let places = self.places.max(other.places);
                let left = self.scaled(places)?;
                let right = other.scaled(places)?;
                let subtract = negative != (op != '+');
                negative = self.negative;
                let units = if op == '%' {
                    left.checked_rem(right)?
                } else if subtract {
                    negative ^= left < right;
                    left.abs_diff(right)
                } else {
                    left.checked_add(right)?
                };
                (units, places)
            }
            _ => return None,
        };
        if units == 0 {
            places = 0;
        }
        if places > 256 {
            return None;
        }
        while places > 0 && units.is_multiple_of(10) {
            places -= 1;
            units /= 10;
        }
        Some(Self {
            units,
            places,
            negative,
        })
    }

    fn value(self) -> Option<f64> {
        let value = format!("{}e-{}", self.units, self.places)
            .parse::<f64>()
            .ok()?;
        Some(if self.negative { -value } else { value })
    }
}

impl<'a> Parser<'a> {
    fn peek(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    fn take(&mut self, symbol: char) {
        self.rest = &self.rest[symbol.len_utf8()..];
    }

    fn expression(&mut self, minimum: u8) -> Option<Number> {
        let mut result = self.operand()?;

        while let Some(symbol) = self.peek() {
            let (left, right) = match symbol {
                '+' | '-' | '−' => (1, 2),
                '*' | '×' | '/' | '÷' | '%' => (3, 4),
                '^' => (6, 6),
                _ => break,
            };

            if left < minimum {
                break;
            }

            self.operation = true;
            self.take(symbol);
            let other = self.expression(right)?;
            let (value, operand) = (result.value, other.value);
            let exact = result
                .exact
                .zip(other.exact)
                .and_then(|(left, right)| left.apply(symbol, right));
            let value = match symbol {
                '+' => value + operand,
                '-' | '−' => value - operand,
                '*' | '×' => value * operand,
                '/' | '÷' => value / operand,
                '%' => exact.and_then(Decimal::value).unwrap_or(value % operand),
                '^' => value.powf(operand),
                _ => unreachable!("matched with its binding power above"),
            };

            if !value.is_finite() {
                return None;
            }
            result = Number { value, exact };
        }

        Some(result)
    }

    fn operand(&mut self) -> Option<Number> {
        let symbol = self.peek()?;

        match symbol {
            '(' => {
                self.operation = true;
                self.take(symbol);
                let value = self.expression(0)?;

                if self.peek()? != ')' {
                    return None;
                }

                self.take(')');
                Some(value)
            }
            '+' | '-' | '−' => {
                self.take(symbol);
                let mut number = self.expression(5)?;
                if symbol != '+' {
                    number.value = -number.value;
                    if let Some(exact) = &mut number.exact {
                        exact.negative = !exact.negative;
                    }
                }
                Some(number)
            }
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<Number> {
        let length = self
            .rest
            .bytes()
            .take_while(|byte| byte.is_ascii_digit() || *byte == b'.')
            .count();
        let (number, rest) = self.rest.split_at(length);
        self.rest = rest;
        let value: f64 = number.parse().ok()?;

        value.is_finite().then_some(Number {
            value,
            exact: Decimal::parse(number),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::calculate;

    #[test]
    fn rejects_incomplete_invalid_and_non_finite_input() {
        for expression in [
            "", "42", "2*", "1..2 + 3", "2^1024", "1/0", "0/0", "(2+3", "1+2;3", "foo()",
        ] {
            assert_eq!(calculate(expression), None, "{expression}");
        }

        assert_eq!(calculate(&"(".repeat(257)), None);
    }
}

#[test]
fn remainders_keep_decimal_precision_across_operations() {
    for (expression, result) in [
        ("(0.3 + 0) % 0.1", "0"),
        ("(0.1 + 0.2) % (0.2 - 0.1)", "0"),
        ("(0.3 * 3) % 0.1", "0"),
        ("(0.9 / 3) % 0.1", "0"),
        ("(0.3 ^ 2) % 0.03", "0"),
        ("-(0.300000000000000001 + 0) % 0.1", "-1e-18"),
        ("(0.3 % 0.2) % 0.1", "0"),
        ("(1 / 3) % 0.1", "0.0333333333333"),
    ] {
        assert_eq!(
            calculate(expression).as_deref(),
            Some(result),
            "{expression}"
        );
    }
}
