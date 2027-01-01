pub(crate) use frames::{Frames, VulkanStages};
pub(crate) use mapping::MAP_TIMEOUT;
pub(crate) use wm_core::phase::phase;
pub(crate) use wm_ops_base::diagnostics::frames;
pub(crate) use wm_ops_base::diagnostics::mapping;
pub(crate) use wm_seat_model::client::disconnected;

pub(crate) fn session(name: &str, backend: &str) {
    stilra_log::info!(
        "startup",
        session = name,
        backend = backend,
        "Wayland session"
    );
}

#[cfg(debug_assertions)]
pub(crate) fn test_logging() {
    match stilra_sys::test_string!("WM_TEST_LOG").as_deref() {
        Some("panic") => panic!("test logging panic"),
        Some("rotate") if stilra_log::enabled(stilra_log::Level::Debug, "test") => {
            let payload = "x".repeat(7800);

            for index in 0..900 {
                stilra_log::debug!("test", sequence = index, "{payload}");

                if index % 64 == 63 {
                    stilra_log::flush();
                }
            }
        }
        _ => {}
    }

    stilra_log::debug!("input", "input diagnostics enabled");
    stilra_log::debug!("output", "output diagnostics enabled");
}
