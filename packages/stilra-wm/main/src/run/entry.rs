//! The process entry: parse the command line, start logging, then run.

use std::process::ExitCode;

pub(crate) fn entry() -> ExitCode {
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

    match options.and_then(|options| options.map_or(Ok(()), super::run)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            stilra_log::fatal(error);
            ExitCode::FAILURE
        }
    }
}
