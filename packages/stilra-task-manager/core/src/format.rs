//! Zero-allocation stack string buffer and metric reading formatters.
use std::{fmt, ops::Deref};

pub const UNAVAILABLE: &str = "—";
pub const GB: f64 = 1_000_000_000.0;

/// Fixed-capacity UTF-8 stack buffer for zero-allocation formatting on paint hot paths.
pub struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Default for StackBuf<N> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StackBuf<N> {
    #[inline]
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        // SAFETY invariant: only valid UTF-8 slices from `push_str` are written.
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    #[inline]
    pub fn push_str(&mut self, s: &str) {
        let avail = N.saturating_sub(self.len);
        let bytes = s.as_bytes();
        let copy = if bytes.len() <= avail {
            bytes.len()
        } else {
            let mut end = avail;
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            end
        };
        self.buf[self.len..self.len + copy].copy_from_slice(&bytes[..copy]);
        self.len += copy;
    }

    #[inline]
    pub fn fmt(&mut self, args: fmt::Arguments<'_>) {
        // Truncating fixed-capacity buffer never fails.
        if fmt::Write::write_fmt(self, args).is_err() {
            debug_assert!(false, "StackBuf::write_str is infallible");
        }
    }
}

impl<const N: usize> Deref for StackBuf<N> {
    type Target = str;

    #[inline]
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> fmt::Write for StackBuf<N> {
    #[inline]
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.push_str(s);
        Ok(())
    }
}

#[inline]
pub fn write_fmt_infallible(out: &mut impl fmt::Write, args: fmt::Arguments<'_>) {
    if out.write_fmt(args).is_err() {
        debug_assert!(false, "in-memory fmt::Write unexpectedly failed");
    }
}

#[inline]
pub fn memory(bytes: u64) -> String {
    let mut text = String::new();
    write_memory(&mut text, bytes);
    text
}

/// Appends the memory reading to `out`, so per-row painting can reuse one buffer.
#[inline]
pub fn write_memory(out: &mut impl fmt::Write, bytes: u64) {
    let size = bytes as f64;
    match bytes {
        0 => write_fmt_infallible(out, format_args!("0 MB")),
        1..1_000 => write_fmt_infallible(out, format_args!("{bytes} B")),
        1_000..1_000_000 => write_fmt_infallible(out, format_args!("{:.0} KB", size / 1_000.0)),
        1_000_000..1_000_000_000 => {
            write_fmt_infallible(out, format_args!("{:.0} MB", size / 1_000_000.0))
        }
        _ => write_fmt_infallible(out, format_args!("{:.2} GB", size / GB)),
    }
}

#[inline]
pub fn percent(cpu: Option<f64>) -> String {
    let mut text = String::new();
    write_percent(&mut text, cpu);
    text
}

#[inline]
pub fn write_percent(out: &mut impl fmt::Write, cpu: Option<f64>) {
    match cpu {
        Some(usage) => write_fmt_infallible(out, format_args!("{usage:.1}%")),
        None => write_fmt_infallible(out, format_args!("{UNAVAILABLE}")),
    }
}

/// Appends the number and returns its unit, empty when unavailable.
#[inline]
pub fn write_speed(out: &mut impl fmt::Write, bytes: Option<f64>) -> &'static str {
    let Some(value) = bytes else {
        write_fmt_infallible(out, format_args!("{UNAVAILABLE}"));
        return "";
    };
    if value > 0. && value < 1000. {
        write_fmt_infallible(out, format_args!("{value:.0}"));
        return "B/s";
    }
    let mut reading = value / 1000.;
    for unit in ["KB/s", "MB/s", "GB/s", "TB/s"] {
        if reading < 999.5 {
            let places = usize::from(unit != "KB/s");
            write_fmt_infallible(out, format_args!("{reading:.places$}"));
            return unit;
        }
        reading /= 1000.;
    }
    write_fmt_infallible(out, format_args!("{reading:.0}"));
    "PB/s"
}

#[inline]
pub fn rate(bytes: Option<f64>) -> String {
    let mut text = String::new();
    write_rate(&mut text, bytes);
    text
}

#[inline]
pub fn write_rate(out: &mut impl fmt::Write, bytes: Option<f64>) {
    let unit = write_speed(out, bytes);
    if !unit.is_empty() {
        write_fmt_infallible(out, format_args!(" {unit}"));
    }
}
