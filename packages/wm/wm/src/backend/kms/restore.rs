//! Color restoration follows successful signalling writes, not a pending target.
use super::plan::hdr::ConnectorPlan;
use std::io;

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;

#[derive(Default)]
pub(super) struct ColorRestore {
    required: bool,
}

impl ColorRestore {
    pub(super) fn committed(&mut self, color: &ConnectorPlan, result: &io::Result<()>) {
        if result.is_ok() {
            self.required = color.hdr.is_some()
                || color
                    .settings
                    .iter()
                    .any(|setting| setting.previous != setting.value);
        }
    }

    pub(super) fn restore(&mut self, restore: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        if self.required {
            restore()?;
            self.required = false;
        }
        Ok(())
    }
}
