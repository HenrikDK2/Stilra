//! Re-exports from `crate::handlers` for the unit tests.
pub mod test_control {
    pub use crate::handlers::test_control::matches;
    pub mod capture {
        pub use crate::handlers::test_control::capture::capture;
        pub use crate::handlers::test_control::capture::capture_after;
    }
}
