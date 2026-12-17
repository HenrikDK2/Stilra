//! Rarely used stilra-sys modules for processes: captured child output, anonymous named maps and map cleaning.
#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for system interfaces."
)]

pub mod anon_map;
pub mod clean_maps;
pub mod process_output;
