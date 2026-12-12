use std::{
    io::{self, Write},
    ops::Range,
};

/// Clear writable credential bytes even when no ordinary read follows.
pub fn erase(bytes: &mut [u8]) {
    for byte in bytes {
        // SAFETY: Each reference identifies one initialized, exclusively borrowed byte.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
}

/// Editable UTF-8 credential with fixed storage. Erases removed bytes and
/// never relocates its allocation while it contains a credential.
///
/// ```text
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

    /// Inspect backing storage after clearing in debug verification builds.
    #[cfg(debug_assertions)]
    pub fn is_erased(&self) -> bool {
        self.used == 0 && self.storage.iter().all(|byte| *byte == 0)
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

    /// Replace a UTF-8 range without relocating the backing storage.
    pub fn replace(&mut self, range: Range<usize>, value: &str) -> bool {
        let text = self.text();

        if range.start > range.end
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
            || value.chars().any(char::is_control)
        {
            return false;
        }

        let retained = self.used - range.len();

        if value.len() > self.storage.len() - retained {
            return false;
        }

        let tail = range.start + value.len();
        self.storage.copy_within(range.end..self.used, tail);
        self.storage[range.start..tail].copy_from_slice(value.as_bytes());
        let used = retained + value.len();

        if used < self.used {
            self.erase_from(used);
        } else {
            self.used = used;
        }

        true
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
        erase(&mut self.storage[start..self.used]);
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

/// Take one copyable input event and overwrite its retained queue slot.
pub fn take_input<T: Copy>(slot: &mut T, empty: T) -> T {
    let value = *slot;

    // SAFETY: The slot is initialized, exclusively borrowed and holds a Copy value.
    unsafe { std::ptr::write_volatile(slot, empty) };

    value
}

/// Disable core dumps and unprivileged process inspection while handling credentials.
pub fn disable_dumps() -> io::Result<()> {
    const PR_SET_DUMPABLE: i32 = 4;

    unsafe extern "C" {
        fn prctl(option: i32, ...) -> i32;
    }

    // SAFETY: PR_SET_DUMPABLE takes a scalar flag. All trailing arguments are zero.
    crate::syscall::check(unsafe { prctl(PR_SET_DUMPABLE, 0usize, 0usize, 0usize, 0usize) })?;

    Ok(())
}

/// Check Linux dumpability in isolated credential-handling tests.
#[cfg(feature = "test-switches")]
pub fn dumps_disabled() -> io::Result<bool> {
    const PR_GET_DUMPABLE: i32 = 3;

    unsafe extern "C" {
        fn prctl(option: i32, ...) -> i32;
    }

    // SAFETY: PR_GET_DUMPABLE takes no arguments after its selector.
    let mode = unsafe { prctl(PR_GET_DUMPABLE, 0usize, 0usize, 0usize, 0usize) };
    Ok(crate::syscall::check(mode)? == 0)
}
