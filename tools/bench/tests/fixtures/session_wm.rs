//! Stand-in wm for the session startup tests; `STILRA_BENCH_TEST_WM_MODE` picks the behaviour.

use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::var("STILRA_BENCH_TEST_WM_MODE").as_deref() {
        Ok("ready") => {
            println!("wm-test");
            ExitCode::SUCCESS
        }
        Ok("early-exit") => {
            eprintln!("fatal: fixture startup failed");
            ExitCode::from(23)
        }
        _ => {
            eprintln!("unknown session fixture mode");
            ExitCode::from(64)
        }
    }
}
