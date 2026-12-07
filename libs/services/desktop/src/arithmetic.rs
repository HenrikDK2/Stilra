//! Bounded arithmetic for launchers. Expressions have no names or side effects.

/// Evaluate a calculator query. A bare number requires the `=` prefix so it
/// can also be used as a file search.
///
/// ```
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

    let value = parser.expression(0)?;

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

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    fn take(&mut self, symbol: char) {
        self.rest = &self.rest[symbol.len_utf8()..];
    }

    fn expression(&mut self, minimum: u8) -> Option<f64> {
        let mut value = self.operand()?;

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
            let operand = self.expression(right)?;
            value = match symbol {
                '+' => value + operand,
                '-' | '−' => value - operand,
                '*' | '×' => value * operand,
                '/' | '÷' => value / operand,
                '%' => value % operand,
                '^' => value.powf(operand),
                _ => unreachable!(),
            };

            if !value.is_finite() {
                return None;
            }
        }

        Some(value)
    }

    fn operand(&mut self) -> Option<f64> {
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
                let value = self.expression(5)?;
                Some(if symbol == '+' { value } else { -value })
            }
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<f64> {
        let length = self
            .rest
            .bytes()
            .take_while(|byte| byte.is_ascii_digit() || *byte == b'.')
            .count();
        let (number, rest) = self.rest.split_at(length);
        self.rest = rest;
        let value: f64 = number.parse().ok()?;

        value.is_finite().then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::calculate;

    #[test]
    fn handles_precedence_and_rounding() {
        for (expression, expected) in [
            ("-2^2", "-4"),
            ("2^3^2", "512"),
            ("2^-3", "0.125"),
            ("(.1 + .2) × 10", "3"),
            ("= 42", "42"),
            ("5 % 2", "1"),
        ] {
            assert_eq!(calculate(expression).as_deref(), Some(expected));
        }
    }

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
