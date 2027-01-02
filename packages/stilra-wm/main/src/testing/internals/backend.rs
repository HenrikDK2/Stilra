//! Re-exports from `crate::backend` for the unit tests.
pub use crate::backend::draw;
pub mod headless {
    pub mod events {
        pub use crate::backend::headless::events::Events;
    }
}
pub mod kms {
    pub use crate::backend::kms::is_evdev_token;
    pub mod dispatch {
        pub mod drm {
            pub use crate::backend::kms::dispatch::drm::complete_kms_staging;
            pub use crate::backend::kms::dispatch::drm::complete_vblank_callback;
        }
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
    pub mod handoff {
        pub use crate::backend::kms::handoff::GpuFrame;
        pub use crate::backend::kms::handoff::commit;
        pub use crate::backend::kms::handoff::copies;
        pub use crate::backend::kms::handoff::eligible;
        pub use crate::backend::kms::handoff::gpu_eligible;
        pub use crate::backend::kms::handoff::handoff;
        pub use crate::backend::kms::handoff::transfer;
        pub mod neutral {
            pub use crate::backend::kms::handoff::neutral::BUDGET_NS;
            pub use crate::backend::kms::handoff::neutral::Device;
            pub use crate::backend::kms::handoff::neutral::Fill;
            pub use crate::backend::kms::handoff::neutral::frame;
        }
    }
    pub mod hdr_auto {
        pub use crate::backend::kms::hdr_auto::entry;
        pub use crate::backend::kms::hdr_auto::now;
        pub use crate::backend::kms::hdr_auto::outputs;
    }
    pub mod hdr_switch {
        pub use crate::backend::kms::hdr_switch::Parts;
    }
    pub mod hotplug {
        pub use crate::backend::kms::hotplug::evdev_wakeup_name;
    }
    pub mod pause {
        pub use crate::backend::kms::pause::disarm;
        pub use crate::backend::kms::pause::restore_for_pause;
    }
    pub mod resume {
        pub use crate::backend::kms::resume::on_any_mode;
    }
    pub mod seat {
        pub mod read {
            pub use crate::backend::kms::seat::read::RelAccumulator;
            pub use crate::backend::kms::seat::read::is_routed_pointer_event;
        }
    }
    pub mod session {
        pub use crate::backend::kms::session::Session;
    }
    pub mod start {
        pub use crate::backend::kms::start::Start;
        pub use crate::backend::kms::start::dry_run;
    }
}
