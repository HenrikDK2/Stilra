//! Zero-allocation display wrapper for `std::error::Error` source chains.

use std::fmt;

const MAX_CHAIN_DEPTH: usize = 32;

/// Formats an error and its full `.source()` chain (`outer -> middle -> root`)
/// without intermediate heap allocations.
pub struct ErrorChain<'a>(pub &'a dyn std::error::Error);

impl fmt::Display for ErrorChain<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)?;
        let mut current = self.0.source();
        let mut remaining = MAX_CHAIN_DEPTH;

        while let Some(source) = current {
            if remaining == 0 {
                formatter.write_str(" -> <chain truncated>")?;
                break;
            }

            remaining -= 1;
            formatter.write_str(" -> ")?;
            write!(formatter, "{source}")?;
            current = source.source();
        }

        Ok(())
    }
}

impl fmt::Debug for ErrorChain<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("\"")?;
        fmt::Display::fmt(self, formatter)?;
        formatter.write_str("\"")
    }
}

#[cfg(test)]
mod tests;
