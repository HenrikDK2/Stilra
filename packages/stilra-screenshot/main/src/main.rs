//! Screenshot binary: still capture and annotation.
#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    let _logs = stilra_log::init("screenshot");

    match stilra_app::profiling::on_exit("screenshot", run) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            stilra_log::error!("action", operation = "capture", "{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let folder = stilra_os_api::xdg::pictures_dir()
        .ok_or("no pictures directory")?
        .join("Screenshots");
    stilra_screenshot_editor::run(folder, std::env::args().skip(1))?;
    Ok(())
}
