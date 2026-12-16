//! Strings and numbers: strict RFC 8259 token grammar, plus Python's `NaN`/`Infinity` literals
//! handled in `parse`. Rejected rather than repaired: raw control characters, invalid UTF-8,
//! unpaired surrogate escapes, leading zeros, bare `.`/`e` forms, numbers over
//! [`MAX_NUMBER`] bytes and integers outside `i128`.

use super::parse::{ParseError, Parser};
use super::value::Value;

/// Longest number token accepted, in bytes (an `i128` is 40, a float repr at most 25).
pub(super) const MAX_NUMBER: usize = 64;

impl Parser<'_> {
    fn digits(&mut self) -> usize {
        let start = self.at;

        while self.text.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }

        self.at - start
    }

    pub(super) fn number(&mut self) -> Result<Value, ParseError> {
        let start = self.at;
        let mut float = false;

        if self.text.get(self.at) == Some(&b'-') {
            self.at += 1;
        }

        match self.text.get(self.at) {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err(self.error("invalid number")),
        }

        if self.text.get(self.at) == Some(&b'.') {
            float = true;
            self.at += 1;

            if self.digits() == 0 {
                return Err(self.error("invalid number"));
            }
        }

        if let Some(b'e' | b'E') = self.text.get(self.at) {
            float = true;
            self.at += 1;

            if let Some(b'+' | b'-') = self.text.get(self.at) {
                self.at += 1;
            }

            if self.digits() == 0 {
                return Err(self.error("invalid number"));
            }
        }

        if self.at - start > MAX_NUMBER {
            return Err(self.error("number too long"));
        }

        let digits = std::str::from_utf8(&self.text[start..self.at])
            .map_err(|_| self.error("invalid number"))?;

        if !float {
            if let Ok(number) = digits.parse::<i64>() {
                return Ok(Value::Int(number));
            }

            return digits
                .parse::<i128>()
                .map(Value::Big)
                .map_err(|_| self.error("integer out of range"));
        }

        digits
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|_| self.error("invalid number"))
    }

    fn hex4(&mut self) -> Result<u32, ParseError> {
        let digits = self
            .text
            .get(self.at..self.at + 4)
            .ok_or_else(|| self.error("short \\u escape"))?;

        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err(self.error("bad \\u escape"));
        }

        let text = std::str::from_utf8(digits).map_err(|_| self.error("bad \\u escape"))?;
        let code = u32::from_str_radix(text, 16).map_err(|_| self.error("bad \\u escape"))?;
        self.at += 4;

        Ok(code)
    }

    fn unicode(&mut self) -> Result<char, ParseError> {
        let high = self.hex4()?;

        if (0xdc00..0xe000).contains(&high) {
            return Err(self.error("unpaired surrogate"));
        }

        if !(0xd800..0xdc00).contains(&high) {
            return char::from_u32(high).ok_or_else(|| self.error("bad \\u escape"));
        }

        if !self.text[self.at..].starts_with(b"\\u") {
            return Err(self.error("unpaired surrogate"));
        }

        self.at += 2;
        let low = self.hex4()?;

        if !(0xdc00..0xe000).contains(&low) {
            return Err(self.error("unpaired surrogate"));
        }

        char::from_u32(0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00))
            .ok_or_else(|| self.error("bad \\u escape"))
    }

    fn escape(&mut self, out: &mut String) -> Result<(), ParseError> {
        let byte = *self
            .text
            .get(self.at)
            .ok_or_else(|| self.error("unterminated escape"))?;
        self.at += 1;

        let char = match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => self.unicode()?,
            _ => return Err(self.error("unknown escape")),
        };

        out.push(char);

        Ok(())
    }

    pub(super) fn string(&mut self) -> Result<String, ParseError> {
        self.at += 1;
        let mut out = String::new();

        loop {
            let start = self.at;

            while let Some(&byte) = self.text.get(self.at) {
                if byte == b'"' || byte == b'\\' {
                    break;
                }

                if byte < 0x20 {
                    return Err(self.error("control character in string"));
                }

                self.at += 1;
            }

            let run = std::str::from_utf8(&self.text[start..self.at])
                .map_err(|_| self.error("invalid UTF-8 in string"))?;
            out.push_str(run);

            match self.text.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    self.escape(&mut out)?;
                }
                _ => return Err(self.error("unterminated string")),
            }
        }
    }
}
