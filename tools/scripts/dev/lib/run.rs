//! `tools/scripts/dev/run [--tee] [--tail N] [--grace MS] NAME -- CMD...`: run a long command with
//! its output in `.target/logs/NAME.log` and print a short digest (exit code, duration, failure
//! lines, log path). `--tail N` also prints the last N log lines when CMD passes. Exits with CMD's
//! code.
//! Standalone: compiled with plain rustc by the `run` shim, so CI can wrap a step that builds
//! stilra-dev. SIGINT, SIGTERM and SIGHUP go to the command's process group, SIGKILL
//! after the grace of 5000 ms.
#![expect(unsafe_code, reason = "std exposes no getrusage or signal handlers")]

use std::ffi::c_int;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod run_digest;

use run_digest::{digest, word};

const USAGE: &str = "usage: tools/scripts/dev/run [--tee] [--tail N] [--grace MS] NAME -- CMD...";
/// Milliseconds between the cancelling signal and SIGKILL.
const GRACE: u64 = 5000;
static GROUP: AtomicI32 = AtomicI32::new(0);
static CANCEL: AtomicI32 = AtomicI32::new(0);

unsafe extern "C" {
    fn signal(signum: c_int, handler: usize) -> usize;
    fn kill(pid: c_int, signum: c_int) -> c_int;
    fn getrusage(who: c_int, usage: *mut [i64; 18]) -> c_int;
}

extern "C" fn cancel(signum: c_int) {
    CANCEL.store(signum, SeqCst);
    let group = GROUP.load(SeqCst);
    if group > 0 {
        // SAFETY: kill is async-signal-safe and takes plain integers.
        unsafe { kill(-group, signum) };
    }
}

fn forward(signum: c_int) {
    let group = GROUP.load(SeqCst);
    if group > 0 {
        // SAFETY: kill takes plain integers; a vanished group only yields an error.
        unsafe { kill(-group, signum) };
    }
}

fn record(target: &str, name: &str, seconds: f64, code: i64) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut usage = [0i64; 18];
    // SAFETY: getrusage fills the 144-byte `struct rusage` this array provides.
    unsafe { getrusage(-1, &mut usage) };
    let seconds_of = |s: i64, us: i64| s as f64 + us as f64 / 1e6;
    let revision = std::env::var("GITHUB_SHA").map_or("null".into(), |sha| {
        format!("\"{}\"", sha.replace('\\', "\\\\").replace('"', "\\\""))
    });
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let json = format!(
        "{{\"schema_version\":1,\"timestamp\":{now},\"phase\":\"{name}\",\"wall_seconds\":{seconds},\
         \"exit_code\":{code},\"child_user_seconds\":{},\"child_system_seconds\":{},\
         \"child_peak_rss_kib\":{},\"available_cpus\":{cpus},\"revision\":{revision}}}\n",
        seconds_of(usage[0], usage[1]),
        seconds_of(usage[2], usage[3]),
        usage[4],
    );
    let append = |file: &str, text: String| {
        let path = PathBuf::from(target).join("logs").join(file);
        if let Ok(mut out) = OpenOptions::new().append(true).create(true).open(path) {
            let _ = out.write_all(text.as_bytes());
        }
    };
    append(
        "timings.tsv",
        format!("{now}\t{name}\t{seconds:.1}\t{code}\n"),
    );
    append("command-metrics.jsonl", json);
}

struct Args {
    name: String,
    command: Vec<String>,
    tail: usize,
    live: bool,
    grace: Duration,
}

fn parse(mut args: &[String]) -> Option<Args> {
    let (mut tail, mut live, mut grace) = (0, false, GRACE);
    loop {
        match args {
            [flag, rest @ ..] if flag == "--tee" => (live, args) = (true, rest),
            [flag, n, rest @ ..] if flag == "--tail" && number(n) && rest.len() >= 2 => {
                (tail, args) = (n.parse().ok()?, rest);
            }
            [flag, n, rest @ ..] if flag == "--grace" && number(n) && rest.len() >= 2 => {
                (grace, args) = (n.parse().ok()?, rest);
            }
            _ => break,
        }
    }
    let [name, dashes, command @ ..] = args else {
        return None;
    };
    let valid = !name.is_empty() && name.chars().all(|c| word(c) || c == '.' || c == '-');
    (dashes == "--" && !command.is_empty() && valid).then(|| Args {
        name: name.clone(),
        command: command.to_vec(),
        tail,
        live,
        grace: Duration::from_millis(grace),
    })
}

fn number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|c| c.is_ascii_digit())
}

fn execute(args: &Args, log: File) -> std::io::Result<i64> {
    let mut command = Command::new(&args.command[0]);
    command
        .args(&args.command[1..])
        .stdin(Stdio::null())
        .process_group(0);
    let reader = if args.live {
        let (reader, writer) = std::io::pipe()?;
        command.stdout(writer.try_clone()?).stderr(writer);
        Some(reader)
    } else {
        command.stdout(log.try_clone()?).stderr(log.try_clone()?);
        None
    };
    for signum in [2, 15, 1] {
        // SAFETY: `cancel` only touches atomics and calls kill.
        unsafe { signal(signum, cancel as *const () as usize) };
    }
    let mut child = command.spawn()?;
    drop(command);
    GROUP.store(child.id() as i32, SeqCst);
    if CANCEL.load(SeqCst) != 0 {
        forward(CANCEL.load(SeqCst));
    }
    let grace = args.grace;
    std::thread::spawn(move || {
        while CANCEL.load(SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(grace);
        forward(9);
    });
    let mut failure = None;
    if let Some(mut reader) = reader {
        let (mut log, mut mirror, mut chunk) = (log, true, vec![0u8; 65536]);
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(error) = log.write_all(&chunk[..n]) {
                        failure = Some(error);
                        break;
                    }

                    if mirror {
                        let mut out = std::io::stdout().lock();
                        mirror = out
                            .write_all(&chunk[..n])
                            .and_then(|()| out.flush())
                            .is_ok();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => {
                    failure = Some(error);
                    break;
                }
            }
        }
    }

    if failure.is_some() {
        forward(9);
    }

    let status = child.wait()?;
    if let Some(error) = failure {
        return Err(error);
    }

    let cancelled = CANCEL.load(SeqCst);
    if cancelled != 0 {
        forward(9);
    }
    let code = status
        .code()
        .map_or_else(|| -i64::from(status.signal().unwrap_or(1)), i64::from);
    Ok(if cancelled != 0 && code == 0 {
        -i64::from(cancelled)
    } else {
        code
    })
}

fn say(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

pub fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let Some(args) = parse(&words) else {
        eprintln!("{USAGE}\nThe grace is {GRACE} ms unless given.");
        return ExitCode::from(2);
    };
    let root = std::env::var("CARGO_TARGET_DIR")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or(".target".into());
    let mut log_path = PathBuf::from(&root)
        .join("logs")
        .join(format!("{}.log", args.name));
    let name = &args.name;
    let start = Instant::now();
    let ran = (|| {
        std::fs::create_dir_all(log_path.parent().unwrap())?;
        let mut log = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&log_path)?;
        match log.try_lock() {
            Ok(()) if log.metadata()?.is_file() => log.set_len(0)?,
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                log_path.set_file_name(format!("{name}.{}.log", std::process::id()));
                log = File::create_new(&log_path)?;
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }

        let code = execute(&args, log.try_clone()?)?;
        Ok::<_, std::io::Error>((code, log))
    })();
    let (code, _log_lock) = match ran {
        Ok(result) => result,
        Err(error) => {
            eprintln!("{name}: cannot run {}: {error}", args.command[0]);
            record(&root, name, start.elapsed().as_secs_f64(), 127);
            return ExitCode::from(127);
        }
    };
    let elapsed = start.elapsed().as_secs_f64();
    record(&root, name, elapsed, code);
    let status = if code == 0 {
        "ok".into()
    } else {
        format!("FAILED exit {code}")
    };
    say(&format!("{name}: {status} in {elapsed:.1}s"));
    let exit = ExitCode::from(if code >= 0 {
        code as u8
    } else {
        (128 - code) as u8
    });
    if args.live {
        say(&format!("log {}", log_path.display()));
        return exit;
    }
    let text = std::fs::read(&log_path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let lines = digest(&text);
    if code != 0 {
        if lines.is_empty() {
            say("(no recognised failure line; read the log tail)");
        }
        lines.iter().for_each(|line| say(line));
    } else if args.tail > 0 {
        let all: Vec<&str> = text.lines().collect();
        say(&all[all.len().saturating_sub(args.tail)..].join("\n"));
    } else {
        for line in lines.iter().filter(|l| {
            l.trim_start().starts_with("test result:") || l.trim_start().starts_with("Summary [")
        }) {
            say(line);
        }
    }
    say(&format!("log {}", log_path.display()));
    exit
}
