//! Re-exports from `crate::handlers`.
pub use crate::handlers::register;
pub mod cleanup {}
pub mod pass {
    pub use crate::handlers::pass::HOOKS;
}
pub mod selection {
    pub mod dnd {}
}
pub mod test_control {
    pub use crate::handlers::test_control::matches;
    pub mod capture {
        pub use crate::handlers::test_control::capture::capture;
        pub use crate::handlers::test_control::capture::capture_after;
    }
}
