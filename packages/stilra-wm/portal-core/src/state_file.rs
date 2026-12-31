//! Line-based state files under `$XDG_STATE_HOME/stilra`: tab-separated,
//! escaped fields, replaced atomically.
use std::{
    borrow::Cow,
    fmt::{self, Write},
    io,
    path::{Path, PathBuf},
};

use stilra_os_api::{AtomicWrite, xdg};

/// `$XDG_STATE_HOME/stilra/<name>`; `None` when neither XDG_STATE_HOME nor
/// HOME is set.
pub fn state_file(name: &str) -> Option<PathBuf> {
    let state = xdg::state_home().or_else(|| {
        // Keep the relative path used by the portal when HOME is explicitly empty.
        std::env::var_os("HOME")
            .filter(|home| home.is_empty())
            .map(|_| PathBuf::from(".local/state"))
    })?;

    Some(state.join("stilra").join(name))
}

/// Replaces `path` with `text` through a temporary file and rename, mode 0600.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    // No fsync: this runs on the portal's single epoll loop, and a stall there
    // stutters live PipeWire streams. The rename still replaces atomically.
    AtomicWrite::private(path)
        .without_sync()
        .write(text.as_bytes())
}

/// Appends written text to a line with the file's escapes.
pub struct Escaped<'text>(pub &'text mut String);

impl Escaped<'_> {
    /// The unescaped tab between two fields.
    pub fn separate(&mut self) -> fmt::Result {
        self.0.push('\t');

        Ok(())
    }
}

impl Write for Escaped<'_> {
    #[inline]
    fn write_str(&mut self, field: &str) -> fmt::Result {
        let mut plain = 0;

        for (index, byte) in field.bytes().enumerate() {
            let escape = match byte {
                b'\t' => "\\t",
                b'\n' => "\\n",
                b'\r' => "\\r",
                b'\\' => "\\\\",
                _ => continue,
            };

            self.0.push_str(&field[plain..index]);
            self.0.push_str(escape);
            plain = index + 1;
        }

        self.0.push_str(&field[plain..]);

        Ok(())
    }
}

/// Exactly `N` tab-separated fields of `line`, unescaped.
pub fn fields<const N: usize>(line: &str) -> Option<[Cow<'_, str>; N]> {
    let mut split = line.split('\t');
    let mut fields = [const { Cow::Borrowed("") }; N];

    for field in &mut fields {
        *field = unescape(split.next()?)?;
    }

    split.next().is_none().then_some(fields)
}

/// `None` for an unknown escape or a trailing backslash (malformed line).
fn unescape(field: &str) -> Option<Cow<'_, str>> {
    if !field.contains('\\') {
        return Some(Cow::Borrowed(field));
    }

    let mut text = String::with_capacity(field.len());
    let mut characters = field.chars();

    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }

        match characters.next()? {
            't' => text.push('\t'),
            'n' => text.push('\n'),
            'r' => text.push('\r'),
            '\\' => text.push('\\'),
            _ => return None,
        }
    }

    Some(Cow::Owned(text))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn escape_and_unescape_preserve_carriage_returns_and_newlines() {
        let raw = "app\rwith\r\ncr\tand\\slash\r";
        let mut escaped = String::new();
        Escaped(&mut escaped).write_str(raw).unwrap();
        assert!(!escaped.contains(['\r', '\n', '\t']));
        assert_eq!(unescape(&escaped).as_deref(), Some(raw));
        assert!(unescape("bad\\x").is_none());
        assert!(unescape("trailing\\").is_none());
    }
}
