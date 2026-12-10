//! bench-idle scenario names, sizes and client launch helpers.

use crate::client::{Pipes, Proc};
use crate::common::Result;
use crate::session::Session;
use std::io::{BufReader, Read};
use std::path::Path;

pub const SHM_SIZE: &str = "4372x2498";
/// A ~4 MB scale-2 commit: the tiled window fills a small output, so its buffer is ~1280x800.
pub const SHM_SMALL: &str = "1280x800";
pub const MOTION_HZ: u64 = 1000;
pub const MOTION_BATCH: u64 = 50;
pub const BANNER_KEY: &str = "Super+F8";
/// The banner shows for 3 s; re-arm before it expires so it stays up the whole window.
pub const BANNER_PERIOD_S: f64 = 2.5;
pub const CONFIG: &str =
    "output {\n scale = 1.15\n}\nkeybinds {\n Super+F8 = spawn stilra-bench-missing-program\n}\n";

/// Scenarios whose cost is loop pacing, not composition: run on the fake-clock KMS path.
pub const PACED: [&str; 3] = ["callback-loop", "motion-1000hz", "kms-frames"];
/// Run only when `--scenarios` names them; they have no stored limits.
pub const OPT_IN: [&str; 7] = [
    "scale2-shm-4mb-30hz",
    "scale2-argb-30hz",
    "scale2-static-30hz",
    "scale2-argb-static-30hz",
    "scale2-argb-same-30hz",
    "scale2-argb-line-30hz",
    "scale2-argb-same-idle",
];
pub const SCENARIOS: [&str; 16] = [
    "scale2-shm-2hz",
    "scale2-shm-30hz",
    "scale2-shm-4mb-30hz",
    "scale2-argb-30hz",
    "scale2-static-30hz",
    "scale2-argb-static-30hz",
    "scale2-argb-same-30hz",
    "scale2-argb-line-30hz",
    "scale2-argb-same-idle",
    "callback-loop",
    "dmabuf-sampled",
    "motion-1000hz",
    "animate",
    "kms-frames",
    "banner",
    "desktop",
];

pub fn output_size(name: &str) -> Option<&'static str> {
    (name == "scale2-shm-4mb-30hz").then_some("760x480")
}

pub fn udmabuf_available() -> bool {
    std::fs::File::options()
        .read(true)
        .write(true)
        .open("/dev/udmabuf")
        .is_ok()
}

/// Reason a scenario cannot run on this machine.
pub fn skipped(name: &str) -> Option<&'static str> {
    (name == "dmabuf-sampled" && !udmabuf_available()).then_some("no /dev/udmabuf")
}

/// A client whose stdout nobody reads: drain it so it never blocks (the Python used DEVNULL).
pub fn quiet(
    session: &mut Session,
    bin: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<Proc> {
    let mut proc = tool(
        session,
        bin,
        args,
        env,
        Pipes {
            stdin: false,
            stdout: true,
            stderr: false,
        },
    )?;
    drain(proc.stdout.take().ok_or("client stdout")?);

    Ok(proc)
}

pub fn tool(
    session: &mut Session,
    bin: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    pipes: Pipes,
) -> Result<Proc> {
    let env: Vec<(String, String)> = env
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();

    session.spawn(&bin.join("wm-bench"), args, &env, pipes)
}

/// Read a client's stdout to EOF so it never blocks on a full pipe.
pub fn drain(stream: impl Read + Send + 'static) {
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut BufReader::new(stream), &mut std::io::sink());
    });
}
