//! Re-exports from `crate::backend` for the unit tests.
pub use crate::backend::draw;
pub mod kms {
    pub use crate::backend::kms::is_evdev_token;
    pub mod dry_run {
        pub use crate::backend::kms::dry_run::dry_run;
    }
    pub mod session {
        pub use crate::backend::kms::session::Session;
        pub use crate::backend::kms::session::SessionLink;
    }
}
