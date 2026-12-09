//! Number-list scanning shared by path data, transforms, points and view boxes.

/// Cursor over ASCII text that reads SVG numbers.
pub struct Scanner<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Scanner<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            position: 0,
        }
    }

    /// Skips whitespace and at most one comma.
    pub fn skip_separators(&mut self) {
        self.skip_whitespace();

        if self.peek() == Some(b',') {
            self.position += 1;
            self.skip_whitespace();
        }
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.position += 1;
        }
    }

    pub fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    pub fn advance(&mut self) {
        self.position += 1;
    }

    pub fn at_end(&mut self) -> bool {
        self.skip_whitespace();

        self.position >= self.bytes.len()
    }

    /// Reads the next number, with an optional trailing `px` unit.
    pub fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let start = self.position;

        self.take_if(|byte| byte == b'+' || byte == b'-');
        let integer_digits = self.take_digits();
        let mut fraction_digits = 0;

        if self.take_if(|byte| byte == b'.') {
            fraction_digits = self.take_digits();
        }

        if integer_digits + fraction_digits == 0 {
            self.position = start;

            return None;
        }

        self.take_exponent();
        let text = std::str::from_utf8(&self.bytes[start..self.position]).ok()?;
        let value = text.parse::<f32>().ok().filter(|value| value.is_finite())?;

        if self.bytes[self.position..].starts_with(b"px") {
            self.position += 2;
        }

        Some(value)
    }

    /// Reads an arc flag, which may be written without separators.
    pub fn flag(&mut self) -> Option<bool> {
        self.skip_separators();

        let flag = match self.peek()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };

        self.position += 1;

        Some(flag)
    }

    fn take_if(&mut self, accepts: impl Fn(u8) -> bool) -> bool {
        let accepted = self.peek().is_some_and(accepts);

        if accepted {
            self.position += 1;
        }

        accepted
    }

    fn take_digits(&mut self) -> usize {
        let start = self.position;

        while self.take_if(|byte| byte.is_ascii_digit()) {}

        self.position - start
    }

    /// Consumes `e5` or `E-3`, leaving a bare `e` (as in `em`) alone.
    fn take_exponent(&mut self) {
        let start = self.position;

        if !self.take_if(|byte| byte == b'e' || byte == b'E') {
            return;
        }

        self.take_if(|byte| byte == b'+' || byte == b'-');

        if self.take_digits() == 0 {
            self.position = start;
        }
    }
}

/// Parses every number in `text`, stopping at the first token that is not one.
pub fn numbers(text: &str) -> Vec<f32> {
    let mut scanner = Scanner::new(text);
    let mut values = Vec::new();

    while let Some(value) = scanner.number() {
        values.push(value);
    }

    values
}

/// Parses a single length such as `48`, `48px` or `0.5`; other units are rejected.
pub fn length(text: &str) -> Option<f32> {
    let mut scanner = Scanner::new(text);
    let value = scanner.number()?;

    scanner.at_end().then_some(value)
}
