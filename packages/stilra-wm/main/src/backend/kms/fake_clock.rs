//! Lives in `wm_backend_loop::fake_clock`; these tests need the whole compositor.
pub(crate) use wm_backend_loop::fake_clock::*;

#[cfg(feature = "unit-tests")]
mod controls {
    use crate::input::input_devices::apply::DeviceApplyState as _;
    use crate::input::input_devices::lifecycle::DeviceLifecycleState as _;
    use wm_backend_loop::fake_clock::controls::Controls;
    use wm_input::devices::Spec;

    mod tests;
}

#[cfg(feature = "unit-tests")]
mod power {
    mod tests;
}
