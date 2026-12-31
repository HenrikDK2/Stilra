//! `stilra-profile`: record and analyze Stilra desktop profiles.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match stilra_profile::cli::run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("stilra-profile: {error}");
            ExitCode::from(1)
        }
    }
}
