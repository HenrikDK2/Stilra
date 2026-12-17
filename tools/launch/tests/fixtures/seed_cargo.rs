//! Stand-in for `cargo build` in the seed-target wrapper test: logs the working directory and
//! target directory, then links `SEED_TEST_TOOL` as the built `stilra-launch`.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let target = std::env::var("CARGO_TARGET_DIR").expect("CARGO_TARGET_DIR");
    let cwd = std::env::current_dir().expect("cwd");
    let log = std::env::var_os("SEED_CARGO_LOG").expect("SEED_CARGO_LOG");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .expect("open cargo log");
    writeln!(file, "{}\n{target}", cwd.display()).expect("write cargo log");

    if let Some(status) = std::env::var("SEED_CARGO_STATUS")
        .ok()
        .and_then(|s| s.parse::<u8>().ok())
        .filter(|s| *s != 0)
    {
        return ExitCode::from(status);
    }

    let debug = std::path::Path::new(&target).join("debug");
    std::fs::create_dir_all(&debug).expect("create debug dir");
    let link = debug.join("stilra-launch");
    let _ = std::fs::remove_file(&link);
    let tool = std::env::var_os("SEED_TEST_TOOL").expect("SEED_TEST_TOOL");
    std::os::unix::fs::symlink(tool, link).expect("link tool");
    ExitCode::SUCCESS
}
