//! The gate queue against real processes: never more than two gates at once, and a killed
//! holder frees its slot.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

type Outcome = Result<(), Box<dyn std::error::Error>>;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("run-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("gates"))?;
        Ok(Self(dir))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {error}", self.0.display());
        }
    }
}

/// A fake `cargo` that records how many gates run at once, then holds its slot.
fn gate_program(dir: &Dir, hold: &str) -> std::io::Result<String> {
    let path = dir.0.join("cargo");
    let script = format!(
        "#!/bin/sh\ntouch \"$GATES/$$\"\nls \"$GATES\" | wc -l >> \"$GATES.max\"\n{hold}\nrm \"$GATES/$$\"\n"
    );
    std::fs::write(&path, script)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    Ok(path.display().to_string())
}

fn gate_command(dir: &Dir, cargo: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_run"));
    command
        .args([cargo, "xtask", "gate"])
        .current_dir(&dir.0)
        .env("XDG_RUNTIME_DIR", &dir.0)
        .env("GATES", dir.0.join("gates"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    command
}

#[test]
fn at_most_two_gates_run_at_once() -> Outcome {
    let dir = Dir::new("queue")?;
    // The gates hold their slots until released, so the third has to queue.
    let cargo = gate_program(&dir, "until [ -e \"$GATES.go\" ]; do sleep 0.02; done")?;
    let children: Vec<_> = (0..3)
        .map(|_| gate_command(&dir, &cargo).spawn())
        .collect::<Result<_, _>>()?;
    while std::fs::read_dir(dir.0.join("gates"))?.count() < 2 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::thread::sleep(std::time::Duration::from_millis(150));
    std::fs::write(dir.0.join("gates.go"), "")?;
    let mut queued = 0;
    for child in children {
        let out = child.wait_with_output()?;
        assert!(out.status.success());
        queued += String::from_utf8_lossy(&out.stderr)
            .matches("gate queued: place")
            .count();
    }
    let counts = std::fs::read_to_string(dir.0.join("gates.max"))?;
    let most = counts
        .lines()
        .filter_map(|l| l.trim().parse::<u32>().ok())
        .max();
    assert_eq!(most, Some(2), "{counts}");
    assert_eq!(queued, 1);
    Ok(())
}

#[test]
fn a_killed_gate_frees_its_slot() -> Outcome {
    let dir = Dir::new("queue-kill")?;
    let slow = gate_program(&dir, "sleep 30")?;
    let mut holders = vec![
        gate_command(&dir, &slow).spawn()?,
        gate_command(&dir, &slow).spawn()?,
    ];
    while std::fs::read_dir(dir.0.join("gates"))?.count() < 2 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let fast = gate_program(&dir, "sleep 0")?;
    let waiter = gate_command(&dir, &fast).spawn()?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    // Kill a holder and its sleeping child; the waiter must then finish.
    let first = holders.remove(0);
    stop(first)?;
    let out = waiter.wait_with_output()?;
    assert!(out.status.success());
    for holder in holders {
        stop(holder)?;
    }
    Ok(())
}

/// Kill a process and its children, then reap it.
fn stop(mut child: std::process::Child) -> std::io::Result<()> {
    Command::new("pkill")
        .args(["-9", "-P", &child.id().to_string()])
        .status()?;
    child.kill()?;
    child.wait()?;
    Ok(())
}
