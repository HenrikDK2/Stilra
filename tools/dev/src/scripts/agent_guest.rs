//! `agent-guest shm|zip`: run focused tests that need a stock guest kernel or the system-installed
//! `bsdtar`. Debian 13 amd64. No root, KVM, host filesystem mounts or guest network required.

use super::guest_image::{Image, TempWork, build_binary, copy_libraries, init_script};
use crate::common::Result;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

const SHM_TEST: &str =
    "handlers::surface::shm::warm::tests::quiet_pools_are_unmapped_one_sweep_after_their_last_read";
const ZIP_TEST: &str = "compress::tests::encrypted_zip_requires_the_matching_password";

fn packages() -> Result<String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let output = Command::new(exe)
        .args(["cloud-packages", "guest"])
        .output()
        .map_err(|e| e.to_string())?;

    if !output.status.success() {
        return Err("agent-guest: guest packages are unavailable".into());
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string())
}

/// Boot the guest and mirror its serial console to stdout and `serial.log`.
fn boot(work: &Path) -> Result<()> {
    let local = work.join("local");
    let kernel = std::fs::read_dir(local.join("boot"))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("vmlinuz-"))
        .min()
        .ok_or("agent-guest: no guest kernel")?;
    let library = format!("{}/usr/lib/x86_64-linux-gnu", local.display());
    let library =
        std::env::var("LD_LIBRARY_PATH").map_or(library.clone(), |old| format!("{library}:{old}"));
    let mut child = Command::new("timeout")
        .current_dir(work)
        .env("LD_LIBRARY_PATH", library)
        .args([
            "120",
            "local/usr/bin/qemu-system-x86_64",
            "-L",
            "local/usr/share/qemu",
        ])
        .args([
            "-bios",
            "local/usr/share/seabios/bios-256k.bin",
            "-nodefaults",
            "-nic",
            "none",
            "-no-reboot",
        ])
        .args([
            "-machine",
            "accel=tcg",
            "-cpu",
            "max",
            "-m",
            "1536",
            "-nographic",
            "-serial",
            "stdio",
        ])
        .args([
            "-kernel",
            &format!("local/boot/{kernel}"),
            "-initrd",
            "guest.gz",
        ])
        .args(["-append", "console=ttyS0 quiet panic=1"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut serial = std::fs::File::create(work.join("serial.log")).map_err(|e| e.to_string())?;
    let mut stdout = child.stdout.take().ok_or("agent-guest: no console")?;
    let mut buffer = [0u8; 4096];

    loop {
        let count = stdout.read(&mut buffer).map_err(|e| e.to_string())?;

        if count == 0 {
            break;
        }

        let text: Vec<u8> = buffer[..count]
            .iter()
            .copied()
            .filter(|&b| b != b'\r')
            .collect();
        let _ = std::io::stdout().write_all(&text);
        let _ = std::io::stdout().flush();
        serial.write_all(&text).map_err(|e| e.to_string())?;
    }

    let _ = child.wait();

    Ok(())
}

fn verdict(work: &Path) -> Result<()> {
    let log = std::fs::read_to_string(work.join("serial.log")).map_err(|e| e.to_string())?;

    if log.lines().any(|line| line == "TEST_EXIT=0")
        && log.contains("test result: ok. 1 passed; 0 failed")
    {
        return Ok(());
    }

    Err(String::new())
}

fn execute(kind: &str) -> Result<()> {
    // stilra-wm's unit tests run from its `unit` test binary.
    let (package, select, target, test) = if kind == "shm" {
        ("stilra-wm", &["--test", "unit"][..], "unit", SHM_TEST)
    } else {
        ("files-ops", &["--lib"][..], "files-ops", ZIP_TEST)
    };
    let work = TempWork::new()?;
    let binary = build_binary(&work.0, package, select, target)?;
    // Only package files persist. Always build a fresh guest with this test executable.
    std::os::unix::fs::symlink(packages()?, work.0.join("local")).map_err(|e| e.to_string())?;
    let image = Image::new(&work.0)?;
    image.install_busybox()?;
    copy_libraries(&image.guest, &binary)?;

    if package == "files-ops" {
        image.install_zip_tools(&binary)?;
    } else {
        let target = image.guest.join("bin/unit-test");
        let status = Command::new("strip")
            .arg("-o")
            .arg(target)
            .arg(&binary)
            .status()
            .map_err(|e| e.to_string())?;

        if !status.success() {
            return Err(String::new());
        }
    }

    image.finish(test, init_script())?;
    boot(&work.0)?;
    verdict(&work.0)
}

pub fn run(args: &[String]) -> ExitCode {
    match args {
        [kind] if kind == "shm" || kind == "zip" => match execute(kind) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                if !message.is_empty() {
                    eprintln!("{message}");
                }

                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: agent-guest shm|zip");
            ExitCode::from(2)
        }
    }
}
