use std::process::ExitCode;
use wayland_server::backend::{ClientId, DisconnectReason};

mod frames;
mod mapping;
pub(crate) use frames::{Frames, VulkanStages};
pub(crate) use mapping::{MAP_TIMEOUT, Mapping, SurfaceLog};
pub(crate) use wm_core::phase::phase;

/// What the compositor records about itself.
pub(crate) struct Diagnostics {
    pub(crate) mapping: Mapping,
    pub(crate) frames: Frames,
    pub(crate) capture: crate::profile::Capture,
    pub(crate) issue: crate::profile::issue::Worker,
    /// Test runs stretch their time limits by this factor.
    pub(crate) time_scale: u32,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            mapping: Default::default(),
            frames: Default::default(),
            capture: Default::default(),
            issue: Default::default(),
            time_scale: 1,
        }
    }
}

pub(crate) fn session(name: &str, backend: &str) {
    stilra_log::info!(
        "startup",
        session = name,
        backend = backend,
        "Wayland session"
    );
}

pub(crate) fn private_client(client: &ClientId, app_id: &str, message: &str) {
    stilra_log::info!("client", client = client, app_id = app_id, "{message}");
}

pub(crate) fn run(
    start: impl FnOnce(crate::args::Options) -> Result<(), Box<dyn std::error::Error>>,
) -> ExitCode {
    let options = crate::args::parse();

    let persistent = options
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .is_some_and(|options| !options.kms_options.dry);
    let _logs = if persistent {
        stilra_log::init_session("wm")
    } else {
        stilra_log::init_stderr("wm")
    };

    match options.and_then(|options| options.map_or(Ok(()), start)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            stilra_log::fatal(error);
            ExitCode::FAILURE
        }
    }
}

pub(crate) fn disconnected(client: ClientId, reason: DisconnectReason) {
    crate::state::lifecycle::quiet::note_disconnect();
    if let DisconnectReason::ProtocolError(error) = reason {
        stilra_log::warn!(
            "protocol",
            client = client,
            interface = error.object_interface,
            object = error.object_id,
            code = error.code,
            "{}",
            error.message
        );

        if error.object_interface.starts_with("wl_shm") || error.message.contains("shm buffer") {
            stilra_log::warn!(
                "shm",
                client = client,
                object = error.object_id,
                code = error.code,
                "{}",
                error.message
            );
        }
    }
}

pub(crate) fn outputs(state: &crate::State) {
    stilra_log::info!(
        "output",
        count = state.outputs.len(),
        "output configuration"
    );

    for output in &state.outputs {
        let (width, height) = output.native_size();
        stilra_log::info!(
            "output",
            name = output.name,
            width = width,
            height = height,
            refresh_mhz = output.refresh_mhz,
            scale_120 = output.scale.units_120(),
            hdr = output.hdr || state.render.output_color.is_some(),
            "output ready"
        );
    }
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
