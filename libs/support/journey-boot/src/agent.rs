//! The in-sandbox agent: the sandbox's first process, spawning and signalling case processes on
//! the harness's behalf.
//!
//! The harness cannot enter the sandbox's namespaces after start (no capabilities), so every
//! process that must live inside (buses, the session, a restarted session) is started by this
//! agent. One harness connection per sandbox; when it closes the agent exits, which ends the
//! pid namespace and with it every case process.
//!
//! Wire format, one tab-separated line per message (fields never contain tabs or newlines):
//! - `spawn NAME [K=V ...] -- ARGV...` -> `spawned NAME PID`; stdout and stderr append to
//!   `LOGS/NAME.log`; each stdout line is also sent as `line NAME TEXT` (descendants inherit
//!   stdout: a lock client the compositor starts prints `drawn` there).
//! - `kill SIGNAL COMM` -> `killed COMM COUNT` (every process whose `comm` matches).
//! - asynchronously: `exited NAME CODE` or `signaled NAME SIGNAL`.
//! - `failed WHAT REASON` for a request that could not run.

use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

type Out = Arc<Mutex<UnixStream>>;

fn send(out: &Out, fields: &[&str]) {
    let mut line = fields.join("\t");
    line.push('\n');
    let mut stream = out.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Err(error) = stream.write_all(line.as_bytes()) {
        eprintln!("agent reply: {error}");
        if let Err(error) = stream.shutdown(std::net::Shutdown::Both) {
            eprintln!("agent shutdown: {error}");
        }
    }
}

/// Serve one harness connection on `socket`, writing logs to `logs`. Prints `ready` on stdout
/// once the socket accepts.
pub fn serve(socket: &Path, logs: &Path) -> io::Result<()> {
    let listener = UnixListener::bind(socket)?;
    println!("ready");
    io::stdout().flush()?;
    let (stream, _) = listener.accept()?;
    let out: Out = Arc::new(Mutex::new(stream.try_clone()?));

    for line in BufReader::new(stream).lines() {
        let line = line?;
        let fields: Vec<&str> = line.split('\t').collect();

        match fields.as_slice() {
            ["spawn", name, rest @ ..] => {
                if let Err(error) = spawn(&out, logs, name, rest) {
                    send(&out, &["failed", name, &error.to_string()]);
                }
            }
            ["kill", signal, comm] => {
                let count = kill_comm(signal, comm);
                send(&out, &["killed", comm, &count.to_string()]);
            }
            _ => send(&out, &["failed", "request", &line]),
        }
    }

    // Harness gone: returning ends pid 1's child; bwrap's init then ends the namespace.
    Ok(())
}

fn spawn(out: &Out, logs: &Path, name: &str, rest: &[&str]) -> io::Result<()> {
    let split = rest
        .iter()
        .position(|field| *field == "--")
        .ok_or_else(|| io::Error::other("missing --"))?;
    let (env, argv) = (&rest[..split], &rest[split + 1..]);
    let program = argv.first().ok_or_else(|| io::Error::other("empty argv"))?;
    if Path::new(name).file_name() != Some(std::ffi::OsStr::new(name)) {
        return Err(io::Error::other("invalid log name"));
    }

    let log = log_path(logs, name);
    let file = OpenOptions::new().create(true).append(true).open(&log)?;
    let mut command = Command::new(program);
    command
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(file.try_clone()?);

    for pair in env {
        let (key, value) = pair
            .split_once('=')
            .ok_or_else(|| io::Error::other("bad env"))?;
        command.env(key, value);
    }

    let mut child = command.spawn()?;
    send(out, &["spawned", name, &child.id().to_string()]);
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("no stdout"))?;
    let (out, name) = (out.clone(), name.to_owned());
    thread::spawn(move || forward(&out, &name, stdout, file, child));

    Ok(())
}

/// Copy stdout to the log (each line also to the harness) on a thread of its own, and report
/// the exit here: descendants inherit stdout and may hold it open after the child ended, so the
/// exit waits for end-of-stdout only briefly. Without that wait a short-lived child's last line
/// could reach the harness after its `exited`.
fn forward_line(out: &Out, active: &Mutex<bool>, name: &str, line: &str) {
    // Exit and line publication share this barrier even when a descendant holds stdout.
    let forwarding = active.lock().expect("forward state");
    if *forwarding {
        send(out, &["line", name, &line.replace('\t', " ")]);
    }
}

fn forward(
    out: &Out,
    name: &str,
    stdout: impl io::Read + Send + 'static,
    mut log: fs::File,
    mut child: Child,
) {
    let (lines_out, lines_name) = (out.clone(), name.to_owned());
    let active = Arc::new(Mutex::new(true));
    let forwarding = active.clone();
    let (drained, ended) = mpsc::channel::<()>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line.and_then(|line| {
                writeln!(log, "{line}")?;
                Ok(line)
            }) {
                Ok(line) => forward_line(&lines_out, &forwarding, &lines_name, &line),
                Err(error) => {
                    if *forwarding.lock().expect("forward state") {
                        send(&lines_out, &["failed", &lines_name, &error.to_string()]);
                    } else {
                        eprintln!("late {lines_name} output: {error}");
                    }

                    break;
                }
            }
        }

        drop(drained);
    });

    let status = child.wait();
    let _ = ended.recv_timeout(Duration::from_secs(1));

    *active.lock().expect("forward state") = false;
    match status {
        Ok(status) => match (status.code(), status.signal()) {
            (Some(code), _) => send(out, &["exited", name, &code.to_string()]),
            (None, Some(signal)) => send(out, &["signaled", name, &signal.to_string()]),
            (None, None) => send(out, &["exited", name, "-1"]),
        },
        Err(error) => send(out, &["failed", name, &error.to_string()]),
    }
}

/// `LOGS/NAME.log`; a restarted process of the same name appends to the same file.
pub fn log_path(logs: &Path, name: &str) -> PathBuf {
    logs.join(format!("{name}.log"))
}

/// Signal every process in this pid namespace whose `comm` is `comm`; return how many.
fn kill_comm(signal: &str, comm: &str) -> usize {
    let own = std::process::id().to_string();
    let Ok(entries) = fs::read_dir("/proc") else {
        return 0;
    };

    let pids: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|pid| pid.bytes().all(|byte| byte.is_ascii_digit()) && *pid != own)
        .filter(|pid| {
            fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|text| text.trim() == comm)
        })
        .collect();

    if pids.is_empty() {
        return 0;
    }

    // `kill` from the Nix store: signalling needs no unsafe code here.
    let sent = Command::new("kill")
        .arg("-s")
        .arg(signal)
        .args(&pids)
        .output();
    eprintln!("agent: kill -s {signal} {pids:?}: {sent:?}");

    if sent.is_ok_and(|output| output.status.success()) {
        pids.len()
    } else {
        0
    }
}

#[test]
fn trailing_lines_after_exit_stay_out_of_next_run() {
    let (a, mut b) = UnixStream::pair().unwrap();
    let out = Arc::new(Mutex::new(a));
    let active = Mutex::new(true);
    forward_line(&out, &active, "same", "first");
    *active.lock().unwrap() = false;
    forward_line(&out, &active, "same", "late");
    drop(out);
    let mut text = String::new();
    std::io::Read::read_to_string(&mut b, &mut text).unwrap();
    assert_eq!(text, "line\tsame\tfirst\n");
}
