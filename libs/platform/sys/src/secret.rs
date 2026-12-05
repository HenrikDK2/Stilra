use std::io::{self, Write};

/// Editable UTF-8 credential with fixed storage. Erases removed bytes and
/// never relocates its allocation while it contains a credential.
///
/// ```
/// use stilra_sys::secret::SecretInput;
/// let mut input = SecretInput::new(1024);
/// assert!(input.push('x'));
/// input.submit(&mut std::io::sink()).unwrap();
/// assert!(input.is_empty());
/// ```
pub struct SecretInput {
    storage: Box<[u8]>,
    used: usize,
}

impl SecretInput {
    pub fn new(capacity: usize) -> Self {
        Self {
            storage: vec![0; capacity].into_boxed_slice(),
            used: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.used == 0
    }

    /// Reject controls, including helper protocol line delimiters.
    pub fn push(&mut self, character: char) -> bool {
        let length = character.len_utf8();

        if character.is_control() || length > self.storage.len() - self.used {
            return false;
        }

        character.encode_utf8(&mut self.storage[self.used..]);
        self.used += length;

        true
    }

    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.storage[..self.used]).expect("input contains complete characters")
    }

    pub fn pop(&mut self) {
        if let Some(character) = self.text().chars().next_back() {
            self.erase_from(self.used - character.len_utf8());
        }
    }

    pub fn clear(&mut self) {
        self.erase_from(0);
    }

    fn erase_from(&mut self, start: usize) {
        for byte in &mut self.storage[start..self.used] {
            // SAFETY: Each reference identifies one initialized, exclusively borrowed byte.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }

        self.used = start;
    }

    /// Write one reply to an unbuffered helper pipe and erase it on any result.
    pub fn submit(&mut self, pipe: &mut impl Write) -> io::Result<()> {
        let result = pipe.write_all(&self.storage[..self.used]);
        self.clear();

        result.and_then(|()| pipe.write_all(b"\n"))
    }
}

impl Drop for SecretInput {
    fn drop(&mut self) {
        self.clear();
    }
}
