//! Output restoration follows successful signalling writes, not a pending target.
use super::plan::hdr::ConnectorPlan;
use std::io;

#[cfg(feature = "unit-tests")]
#[path = "restore_tests.rs"]
mod tests;

#[cfg(feature = "unit-tests")]
#[path = "restore_output_tests.rs"]
mod output_tests;

/// Keep the two attempts independent. The caller treats VRR as best effort and
/// returns the color result, which already governs cooperative pause failure.
pub(super) fn output(
    enabled: &mut bool,
    disable: impl FnOnce() -> io::Result<()>,
    color: impl FnOnce() -> io::Result<()>,
) -> (io::Result<()>, io::Result<()>) {
    let vrr = if *enabled {
        let result = disable();
        if result.is_ok() {
            *enabled = false;
        }
        result
    } else {
        Ok(())
    };
    (vrr, color())
}

#[derive(Default)]
pub(super) struct ColorRestore {
    required: bool,
}

impl ColorRestore {
    pub(super) fn inherited() -> Self {
        Self { required: true }
    }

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
