use std::fs;
use std::io;
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use stilra_journey_boot::host::{CaseDir, Host};
use stilra_journey_boot::sandbox::processes_in;
use stilra_journey_boot::session::{Desktop, Options};

fn require(condition: bool, message: impl Into<String>) -> io::Result<()> {
    condition
        .then_some(())
        .ok_or_else(|| io::Error::other(message.into()))
}

fn expected_error(mode: &str, error: &io::Error) -> bool {
    let text = error.to_string();
    match mode {
        "readiness-utf8" => {
            error.kind() == io::ErrorKind::InvalidData && text != "invalid bwrap init information"
        }
        "readiness-text" => text.starts_with("sandbox did not start:"),
        "connect" => error.kind() == io::ErrorKind::NotFound,
        // Agent::wait reports the failed command and the child-side spawn error.
        "bus-spawn" => {
            error.kind() == io::ErrorKind::Other
                && text == format!("session-bus: {}", io::Error::from_raw_os_error(2))
        }
        "bus-readiness" => {
            text.starts_with("session-bus printed nothing: Exited") && text.contains("code: 7")
        }
        "pulse" => text.starts_with("pulse fake:"),
        _ => false,
    }
}

fn exercise(host: &Host, mode: &str, name: &str, output: &Path) -> io::Result<()> {
    let mut env = vec![(crate::MODE, mode.to_owned())];
    if mode == "bus-spawn" {
        env.push(("PATH", "/missing-bus-executables".into()));
    }
    let options = Options {
        name: name.to_owned(),
        config: String::new(),
        desktop_entries: Vec::new(),
        env,
    };
    match Desktop::prepare(host, &options) {
        Err(error) => {
            let written = fs::write(
                output.join("error.log"),
                format!("kind={:?}\n{error}\n", error.kind()),
            );
            require(
                expected_error(mode, &error),
                format!("{mode}: unexpected preparation error: {error}"),
            )?;
            written
        }
        Ok(desktop) => {
            require(
                matches!(mode, "drop" | "teardown"),
                format!("{mode}: expected preparation failure"),
            )?;
            require(
                fs::metadata(desktop.dir.runtime.join("pulse"))?
                    .file_type()
                    .is_socket(),
                format!("{mode}: Pulse did not start"),
            )?;
            let competitor = CaseDir::create(&host.repo, name);
            require(
                matches!(competitor, Err(ref error) if error.kind() == io::ErrorKind::WouldBlock),
                format!("{mode}: active desktop lost its case lease"),
            )?;
            if mode == "teardown" {
                let survivors = desktop.teardown()?;
                require(
                    survivors.is_empty(),
                    format!("checked teardown survivors: {survivors:?}"),
                )?;
            } else {
                drop(desktop);
            }
            Ok(())
        }
    }
}

fn preserve_logs(logs: &Path, output: &Path) -> io::Result<()> {
    for entry in fs::read_dir(logs)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            fs::copy(entry.path(), output.join(entry.file_name()))?;
        }
    }
    Ok(())
}

pub fn check(host: &Host, mode: &str, evidence: &Path) -> io::Result<()> {
    let name = format!("lifecycle-{}-{mode}", std::process::id());
    let root = host.repo.join(".target/journey-boot").join(&name);
    let output = evidence.join(mode);
    fs::create_dir(&output)?;
    let result = exercise(host, mode, &name, &output);
    let preserved = preserve_logs(&root.join("logs"), &output);
    result?;
    preserved?;
    require(
        fs::read_to_string(output.join("reached"))? == mode,
        "intended agent mode not reached",
    )?;
    let namespace = fs::read_to_string(output.join("namespace"))?;
    let inode: u64 = namespace
        .strip_prefix("pid:[")
        .and_then(|text| text.strip_suffix(']'))
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| io::Error::other("invalid namespace evidence"))?;
    require(
        fs::read_link("/proc/self/ns/pid")?.to_string_lossy() != namespace,
        "fixture shared the host pid namespace",
    )?;
    // The pidfd wait is the barrier; this is a strict additional assertion, never a retry.
    fs::read_dir("/proc")?;
    let survivors = processes_in(inode);
    require(
        survivors.is_empty(),
        format!("{mode}: namespace survivors: {survivors:?}"),
    )?;
    if matches!(mode, "drop" | "teardown") {
        require(
            !root.join("run/pulse").exists(),
            format!("{mode}: Pulse socket survived cleanup"),
        )?;
    }
    let renewed = CaseDir::create(&host.repo, &name)?;
    require(renewed.root == root, "case reuse changed its root")?;
    fs::write(
        output.join("result.json"),
        format!(
            "{{\"case\":\"{mode}\",\"namespace\":{inode},\"survivors\":[],\"lease_reacquired\":true}}\n"
        ),
    )?;
    println!("sandbox lifecycle {mode}: passed");
    Ok(())
}
