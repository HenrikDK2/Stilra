//! Re-exports from `crate::output` for the unit tests.
pub mod effects {
    pub use crate::output::effects::Effects;
}
pub mod hotplug {
    pub use crate::output::hotplug::apply_output_states;
    pub use crate::output::hotplug::monitors_connected;
    pub use crate::output::hotplug::start_outputs;
}
pub mod output_scale {
    pub use crate::output::output_scale::set_output_scales;
}
pub mod output_size {
    pub use crate::output::output_size::display_replaced;
    pub use crate::output::output_size::outputs_changed;
    pub use crate::output::output_size::sync_output_monitors;
}
pub mod settings {
    pub use crate::output::settings::reload_outputs;
}
