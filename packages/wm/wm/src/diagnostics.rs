use std::process::ExitCode;
use wayland_server::backend::{ClientId, DisconnectReason};

pub(crate) fn run(
    start: impl FnOnce(crate::args::Options) -> Result<(), Box<dyn std::error::Error>>,
) -> ExitCode {
    let options = crate::args::parse();

    let persistent = options
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .is_some_and(|options| !options.check && !options.kms_options.dry);
    let _logs = if persistent {
        stilra_log::init("wm")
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
    }
}

pub(crate) fn outputs(state: &crate::State) {
    let renderer = if state.gpu.is_some() {
        "vulkan"
    } else {
        "software"
    };
    stilra_log::info!("startup", renderer = renderer, "renderer ready");

    for output in &state.outputs {
        stilra_log::info!(
            "output",
            name = output.name,
            size = output.native_size(),
            refresh_mhz = output.refresh_mhz,
            hdr = output.hdr,
            "output ready"
        );
    }
}

#[cfg(debug_assertions)]
pub(crate) fn test_logging() {
    match std::env::var("WM_TEST_LOG").as_deref() {
        Ok("panic") => panic!("test logging panic"),
        Ok("rotate") if stilra_log::enabled(stilra_log::Level::Debug, "test") => {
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
