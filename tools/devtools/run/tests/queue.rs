//! The gate queue against real processes, including failure and cancellation.

mod scratch;

use scratch::Scratch;
use std::fs::{self, File};
use std::io;
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn wait(what: &str, mut ready: impl FnMut() -> io::Result<bool>) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready()? {
        if Instant::now() >= deadline {
            return Err(io::Error::other(format!("timed out waiting for {what}")));
        }

        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

struct Gate {
    child: Child,
    stderr: PathBuf,
    group_live: bool,
}

impl Gate {
    fn queued(&self) -> io::Result<bool> {
        Ok(fs::read_to_string(&self.stderr)?.contains("gate queued: place"))
    }

    fn release(&mut self) {
        drop(self.child.stdin.take());
    }

    fn passed(&mut self) -> io::Result<()> {
        wait("a gate to exit", || {
            let Some(status) = self.child.try_wait()? else {
                return Ok(false);
            };

            self.group_live = !status.success();
            assert!(status.success(), "{status}, {}", self.stderr.display());
            Ok(true)
        })
    }

    fn kill_group(&mut self) -> io::Result<()> {
        if self.group_live {
            let status = Command::new("kill")
                .args(["-KILL", "--", &format!("-{}", self.child.id())])
                .status()?;
            self.child.wait()?;
            self.group_live = false;
            if !status.success() {
                return Err(io::Error::other(format!("kill gate group: {status}")));
            }
        }
        Ok(())
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        if let Err(error) = self.kill_group() {
            eprintln!("{error}");
        }
    }
}

fn program(dir: &Path) -> io::Result<PathBuf> {
    let path = dir.join("cargo");
    fs::create_dir(dir.join("gates"))?;
    fs::write(
        &path,
        concat!(
            "#!/bin/sh\n",
            "touch \"$GATES/$$\"\nls \"$GATES\" | wc -l >> \"$GATES.max\"\n",
            "sh -c 'read -r release || :'\nrm \"$GATES/$$\"\n",
        ),
    )?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    Ok(path)
}

fn gate(dir: &Path, cargo: &Path, id: &str) -> io::Result<Gate> {
    let stderr = dir.join(format!("{id}.stderr"));
    let child = Command::new(env!("CARGO_BIN_EXE_run"))
        .arg(cargo)
        .args(["xtask", "gate"])
        .current_dir(dir)
        .env("XDG_RUNTIME_DIR", dir)
        .env("GATES", dir.join("gates"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(File::create(&stderr)?)
        .process_group(0)
        .spawn()?;
    Ok(Gate {
        child,
        stderr,
        group_live: true,
    })
}

fn started(dir: &Path, count: usize) -> io::Result<()> {
    wait("gate holders", || {
        Ok(fs::read_to_string(dir.join("gates.max"))
            .or_else(|error| {
                if error.kind() == io::ErrorKind::NotFound {
                    Ok(String::new())
                } else {
                    Err(error)
                }
            })?
            .lines()
            .count()
            == count)
    })
}

#[test]
fn at_most_two_gates_run_at_once() -> Outcome {
    let scratch = Scratch::new("queue")?;
    let dir = scratch.path();
    let cargo = program(dir)?;
    let mut gates = [gate(dir, &cargo, "first")?, gate(dir, &cargo, "second")?];
    started(dir, 2)?;
    let mut waiter = gate(dir, &cargo, "waiter")?;
    wait("the third gate to queue", || waiter.queued())?;
    for holder in &mut gates {
        holder.release();
        holder.passed()?;
    }

    waiter.release();
    waiter.passed()?;
    let counts = fs::read_to_string(dir.join("gates.max"))?;
    let most = counts
        .lines()
        .map(|line| line.trim().parse::<u32>())
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .max();
    assert_eq!(most, Some(2), "{counts}");
    Ok(())
}

#[test]
fn a_killed_gate_frees_its_slot() -> Outcome {
    let scratch = Scratch::new("queue-kill")?;
    let dir = scratch.path();
    let cargo = program(dir)?;
    let mut first = gate(dir, &cargo, "first")?;
    let mut second = gate(dir, &cargo, "second")?;
    started(dir, 2)?;
    let mut failed_start = gate(dir, &dir.join("missing/cargo"), "missing")?;
    wait("the missing command to queue", || failed_start.queued())?;
    // Kill only the runner first: its descendants are still holding stdin open.
    first.child.kill()?;
    wait("the missing command to exit", || {
        Ok(failed_start
            .child
            .try_wait()?
            .is_some_and(|status| status.code() == Some(127)))
    })?;
    failed_start.group_live = false;
    first.kill_group()?;
    let mut waiter = gate(dir, &cargo, "waiter")?;
    waiter.release();
    waiter.passed()?;
    second.release();
    second.passed()?;
    Ok(())
}
