use std::fmt::Write;

/// Formats a byte count in decimal units (`B`, `KB`, `MB`, ...).
#[inline]
pub fn bytes(count: u64) -> String {
    let mut text = String::new();
    write_bytes(&mut text, count);
    text
}

/// Appends the size reading to `out`, so per-row painting can reuse one buffer.
#[inline]
pub fn write_bytes(out: &mut String, count: u64) {
    if count < 1000 {
        let _ = write!(out, "{count} B");
        return;
    }

    let mut value = count as f64;

    for symbol in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        value /= 1000.0;

        if value < 1000.0 {
            let _ = write!(out, "{value:.1} {symbol}");
            return;
        }
    }

    let _ = write!(out, "{count} B");
}
