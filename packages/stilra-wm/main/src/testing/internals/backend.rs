//! Re-exports from `crate::backend` for the unit tests.
pub use crate::backend::draw;
pub mod headless {
    pub mod events {
        pub use crate::backend::headless::events::Events;
    }
}
pub mod kms {
    pub use crate::backend::kms::is_evdev_token;
    pub mod dry_run {
        pub use crate::backend::kms::dry_run::dry_run;
    }
    pub mod fake_clock {
        pub use crate::backend::kms::fake_clock::Clock;
        pub use crate::backend::kms::fake_clock::clock;
        pub mod controls {
            pub use crate::backend::kms::fake_clock::controls::Controls;
            pub use crate::backend::kms::fake_clock::controls::Pointer;
        }
        pub mod pause {
            pub use crate::backend::kms::fake_clock::pause::note_pause;
        }
    }
    pub mod session {
        pub use crate::backend::kms::session::Session;
        pub use crate::backend::kms::session::SessionLink;
    }
}
