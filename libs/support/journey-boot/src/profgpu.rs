//! Tier-2 case `profile-gpu` (full suite only): a Vulkan job outlier is attributed to its
//! submit site, dependency, pass, pipeline and allocation, and the capture's overhead and
//! memory-tree evidence is present. Drives the real `stilra-profile` CLI in the sandbox.

use crate::control::Frame;
use crate::host::Host;
use crate::proflogs::Case;
use crate::profperf::{options, session, start, stop, wait_app};
use crate::profreport::need;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::time::Duration;

const F1: u32 = 59;

pub const GPU: Case = Case {
    name: "profile-gpu",
    doc: "docs/usage/troubleshooting.md#troubleshooting",
    risk: "a Vulkan job outlier (submit delay, dependency wait, backdrop, pipeline create, \
           allocation) is not attributed to its submit site or matched in the evidence file",
    run: run_gpu,
};

/// The probe order of the GPU case: (name, background colour, keybind key).
const PROBES: [(&str, &str, u32); 6] = [
    ("baseline", "32b576", F1),
    ("submit", "7912bb", F1 + 1),
    ("dependency", "df7620", F1 + 2),
    ("backdrop", "acca25", F1 + 3),
    ("pipeline", "23bcd7", F1 + 4),
    ("allocation", "b52f37", F1 + 5),
];

fn colour(frame: &Frame, hex: &str) -> bool {
    let value = u32::from_str_radix(hex, 16).unwrap_or(0);
    let (red, green, blue) = ((value >> 16) as u8, (value >> 8) as u8, value as u8);
    let at = 540 * frame.stride as usize + 960 * 4;

    frame.pixels.get(at..at + 3) == Some(&[blue, green, red][..])
}

fn gpu_config(shell: &std::path::Path) -> String {
    let mut config = String::from("output {\n scale = 1.15\n}\nkeybinds {\n");

    for (name, hex, key) in PROBES {
        let code = key - F1 + 1;
        let _ = writeln!(
            config,
            " Mod+F{code} = spawn foot --maximized -a profile-{name} \
             -o colors-dark.background={hex} -o colors-light.background={hex} {}",
            shell.display()
        );
    }

    config + "}\n"
}

fn run_gpu(host: &Host, index: usize) -> io::Result<()> {
    let mut setup = options("profile-gpu", index, gpu_config(&host.shell));
    setup.env = vec![
        ("STILRA_PROFILE_GPU", "1".into()),
        ("WM_TEST_GPU_PROFILE", "1".into()),
        ("MESA_SHADER_CACHE_DISABLE", "true".into()),
        ("STILRA_HEAP_SAMPLE_KIB", "16".into()),
    ];

    session(host, setup, |desktop| {
        let directory = start(desktop)?;
        let trigger = desktop.dir.runtime.join("profile-gpu-probe");

        for (name, hex, key) in PROBES {
            if name != "baseline" {
                let pending = trigger.with_extension("pending");
                fs::write(&pending, name)?;
                fs::rename(&pending, &trigger)?;
            }

            crate::proflogs::chord(desktop.control(), &[125, key])?;
            wait_app(desktop, &format!("profile-{name}"))?;
            let deadline = std::time::Instant::now() + Duration::from_secs(15);

            while !colour(&desktop.control().frame()?, hex) {
                need(std::time::Instant::now() < deadline, || {
                    format!("terminal did not paint probe {name}")
                })?;
                desktop.control().advance_clock(8_000_000)?;
            }
        }

        stop(desktop)?;
        crate::profgpu_checks::gpu_checks(&directory)
    })
}
