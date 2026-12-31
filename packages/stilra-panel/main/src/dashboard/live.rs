//! Capture state integration: re-exports `panel_dashboard_ui::live` with panel rail glue.
mod rail;
#[cfg(test)]
mod tests;

pub use panel_dashboard_ui::live::*;
