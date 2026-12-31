//! D-Bus service for the desktop portal. A frontend can cache our unique bus
//! address between calls, so keep the connection alive and run Files per picker.
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

fn main() {
    let _logs = stilra_log::init("files-portal");

    // Use this installation's Files wrapper, even when the bus has a different PATH.
    let result = std::env::current_exe().and_then(|path| {
        stilra_desktop::file_picker::portal::serve(&path.with_file_name("stilra-files"))
    });
    if let Err(error) = result {
        stilra_log::fatal(format_args!("stilra-files-portal: {error}"));
        std::process::exit(1);
    }
}
