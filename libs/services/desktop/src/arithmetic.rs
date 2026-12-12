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

struct Number<'a> {
    value: f64,
    /// Original unsigned digits, retained through signs and parentheses.
    literal: Option<&'a str>,
}

impl Number<'_> {
    /// Binary rounding can make even 0.3 % 0.1 return almost 0.1. For
    /// literals that fit a common integer scale, divide before rounding.
    fn decimal_remainder(&self, divisor: &Self) -> Option<f64> {
        fn parts(raw: &str) -> (&str, &str) {
            let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
            (whole, fraction.trim_end_matches('0'))
        }

        let left = parts(self.literal?);
        let right = parts(divisor.literal?);
        let scale = left.1.len().max(right.1.len());
        let units = |(whole, fraction): (&str, &str)| {
            format!("{whole}{fraction:0<scale$}").parse::<u128>().ok()
        };
        let remainder = units(left)?.checked_rem(units(right)?)?;
        let value = format!("{remainder}e-{scale}").parse::<f64>().ok()?;

        Some(value.copysign(self.value))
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

    fn expression(&mut self, minimum: u8) -> Option<Number<'a>> {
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
            let value = match symbol {
                '+' => value + operand,
                '-' | '−' => value - operand,
                '*' | '×' => value * operand,
                '/' | '÷' => value / operand,
                '%' => result
                    .decimal_remainder(&other)
                    .unwrap_or_else(|| value % operand),
                '^' => value.powf(operand),
                _ => unreachable!(),
            };

            if !value.is_finite() {
                return None;
            }
            result = Number {
                value,
                literal: None,
            };
        }

        Some(result)
    }

    fn operand(&mut self) -> Option<Number<'a>> {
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
                }
                Some(number)
            }
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<Number<'a>> {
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
            literal: Some(number),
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
