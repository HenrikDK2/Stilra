//! Numbers and strings for the parser.

use crate::json::Json;
use crate::parse::Parser;

impl Parser<'_> {
    fn digits(&mut self) -> usize {
        let start = self.at;

        while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }

        self.at - start
    }

    pub fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        self.at += usize::from(self.bytes.get(self.at) == Some(&b'-'));

        match self.bytes.get(self.at) {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return Err("bad number".into()),
        }

        let mut float = false;

        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            float = true;

            if self.digits() == 0 {
                return Err("bad number".into());
            }
        }

        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            float = true;
            self.at += usize::from(matches!(self.bytes.get(self.at), Some(b'+' | b'-')));

            if self.digits() == 0 {
                return Err("bad number".into());
            }
        }

        let text = std::str::from_utf8(&self.bytes[start..self.at]).map_err(|e| e.to_string())?;

        if float {
            return text
                .parse()
                .map(Json::Float)
                .map_err(|_| "bad number".into());
        }

        // Integers outside i64 saturate: they only ever fail a range check.
        let saturated = if text.starts_with('-') {
            i64::MIN
        } else {
            i64::MAX
        };

        Ok(Json::Int(text.parse().unwrap_or(saturated)))
    }

    pub fn string(&mut self) -> Result<String, String> {
        if self.bytes.get(self.at) != Some(&b'"') {
            return Err("expected string".into());
        }

        self.at += 1;
        let mut out: Vec<u8> = Vec::new();

        loop {
            let Some(&byte) = self.bytes.get(self.at) else {
                return Err("unterminated string".into());
            };

            self.at += 1;

            match byte {
                b'"' => return String::from_utf8(out).map_err(|_| "bad utf-8".into()),
                b'\\' => self.escape(&mut out)?,
                0..=0x1f => return Err("control character in string".into()),
                other => out.push(other),
            }
        }
    }

    fn escape(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        let byte = *self.bytes.get(self.at).ok_or("bad escape")?;
        self.at += 1;

        let plain = match byte {
            b'"' | b'\\' | b'/' => byte,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'b' => 8,
            b'f' => 12,
            b'u' => return self.unicode(out),
            _ => return Err("bad escape".into()),
        };

        out.push(plain);

        Ok(())
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let digits = self.bytes.get(self.at..self.at + 4).ok_or("bad \\u")?;

        if !digits.iter().all(u8::is_ascii_hexdigit) {
            return Err("bad \\u".into());
        }

        self.at += 4;
        let text = std::str::from_utf8(digits).map_err(|e| e.to_string())?;

        u32::from_str_radix(text, 16).map_err(|e| e.to_string())
    }

    /// A lone surrogate becomes U+FFFF, a non-printable character, as Python keeps it unprintable.
    fn unicode(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        let mut code = self.hex4()?;

        if (0xD800..0xDC00).contains(&code) && self.bytes[self.at..].starts_with(b"\\u") {
            let resume = self.at;
            self.at += 2;
            let low = self.hex4()?;

            if (0xDC00..0xE000).contains(&low) {
                code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
            } else {
                self.at = resume;
            }
        }

        let character = char::from_u32(code).unwrap_or('\u{ffff}');
        out.extend_from_slice(character.to_string().as_bytes());

        Ok(())
    }
}
