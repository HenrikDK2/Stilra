//! Archive probing, listing, compression, progress parsing, and extraction verification.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod archiver;
pub mod archiver_progress;
pub mod compress;
pub mod extract_verify;
