use super::{Snapshot, contract, enabled, json_string, stop};
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::marker::PhantomData;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::rc::Rc;
use stilra_os_api::AtomicWrite;
use stilra_sys::time::monotonic_ns;

const FILE_LIMIT: usize = 64;
const RECORD_LIMIT: usize = 512;
const NAME_LIMIT: usize = 128;

pub(super) fn process_start_ticks() -> io::Result<u64> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    stat.rsplit_once(')')
        .and_then(|(_, tail)| tail.split_whitespace().nth(19))
        .and_then(|ticks| ticks.parse().ok())
        .ok_or_else(|| io::Error::other("missing process start ticks"))
}

/// Flush the retained profile on normal exit. Drop this guard on the
/// profile control thread, before tearing down the process.
///
/// ```
/// let _exit_profile = stilra_trace::profile::flush_on_exit("greeter");
/// ```
#[must_use]
pub struct FlushOnExit {
    component: &'static str,
    owner: PhantomData<Rc<()>>,
}

/// Opt in to exit capture if profiling is active when the guard is dropped.
pub fn flush_on_exit(component: &'static str) -> FlushOnExit {
    FlushOnExit {
        component,
        owner: PhantomData,
    }
}

impl Drop for FlushOnExit {
    fn drop(&mut self) {
        if enabled()
            && !std::thread::panicking()
            && let Err(error) = self.write()
        {
            eprintln!("profile exit capture {}: {error}", self.component);
        }
    }
}

impl FlushOnExit {
    fn write(&self) -> io::Result<()> {
        let component = self.component;

        if component.is_empty()
            || component.len() > NAME_LIMIT
            || !component
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(io::Error::other("invalid profile component name"));
        }

        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| io::Error::other("no runtime directory"))?;
        let directory = runtime.join("stilra/profile/exit");
        fs::create_dir_all(&directory)?;
        let pid = std::process::id();
        let start = process_start_ticks()?;
        let process = contract::Process {
            pid,
            process_start_ticks: start,
            tid: None,
            thread_start_ticks: None,
        };

        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
        let exited = monotonic_ns();
        let snapshot = stop();
        let target = directory.join(format!("{component}-{pid}-{start}.trace"));

        publish(&directory, &target, || {
            AtomicWrite::private(&target)
                .without_sync()
                .write_with(|out| {
                    let mut out = BufWriter::new(out);
                    write_tail(&mut out, &snapshot, component, process, boot.trim(), exited)?;
                    out.flush()
                })
        })
    }
}

fn publish(
    directory: &std::path::Path,
    target: &std::path::Path,
    write: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(directory.join(".lock"))?;
    lock.lock()?;

    let mut files = Vec::new();

    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if name.starts_with('.') && name.contains(".trace.tmp-") {
            // A writer can leave one temporary file if killed before rename.
            fs::remove_file(entry.path())?;
        } else if name.ends_with(".trace") && entry.path() != target {
            files.push((entry.metadata()?.modified()?, entry.path()));
        }
    }

    write()?;
    files.sort_unstable();
    let evict = files.len().saturating_sub(FILE_LIMIT - 1);

    for (_, path) in files.into_iter().take(evict) {
        fs::remove_file(path)?;
    }

    Ok(())
}

fn write_tail(
    out: &mut impl Write,
    snapshot: &Snapshot,
    component: &str,
    process: contract::Process,
    boot: &str,
    exited: u64,
) -> io::Result<()> {
    let samples = snapshot.samples();
    let contract::Process {
        pid,
        process_start_ticks: start,
        ..
    } = process;
    let first = samples.len().saturating_sub(RECORD_LIMIT);
    let tail = &samples[first..];
    let dropped = tail
        .iter()
        .filter(|sample| sample.name.len() > NAME_LIMIT)
        .count();
    let overwritten = snapshot.overwritten().saturating_add(first);
    let exhausted = snapshot.dropped();

    let status = if dropped > 0 || overwritten > 0 || exhausted > 0 {
        "partial"
    } else {
        "complete"
    };
    write!(
        out,
        r#"{{"schema_version":{},"clock_domain":"{}","capture_id":null,"boot_id":"{boot}","#,
        contract::SCHEMA_VERSION,
        contract::CLOCK_DOMAIN,
    )?;
    write!(
        out,
        r#""source":"{component}","pid":{pid},"process_start_ticks":{start},"exit_ns":{exited},"#,
    )?;
    write!(out, r#""coverage":{{"exit_ring":{{"status":"{status}","#)?;
    write!(
        out,
        r#""loss":{{"dropped":{dropped},"overwritten":{overwritten},"#,
    )?;
    write!(out, r#""lane_exhausted":{exhausted}}}"#)?;

    if status == "partial" {
        out.write_all(br#","reason":"exit ring lost observations""#)?;
    }

    out.write_all(br#"}},"records":["#)?;

    for (index, sample) in tail
        .iter()
        .filter(|sample| sample.name.len() <= NAME_LIMIT)
        .enumerate()
    {
        if index != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"kind":"#)?;
        json_string(out, sample.name)?;
        write!(
            out,
            r#","pid":{pid},"process_start_ticks":{start},"timestamp_ns":{},"uncertainty_ns":0"#,
            sample.timestamp_ns
        )?;

        if let Some(duration) = sample.duration_ns {
            write!(out, r#","duration_ns":{duration}"#)?;
        }

        let [arg0, arg1, arg2, arg3] = sample.args;
        write!(
            out,
            r#","args":{{"arg0":{arg0},"arg1":{arg1},"arg2":{arg2},"arg3":{arg3},"#,
        )?;
        write!(
            out,
            r#""lane":{},"counter":{}}}}}"#,
            sample.thread, sample.counter
        )?;
    }

    out.write_all(b"]}\n")
}

#[test]
fn failed_publication_keeps_previous_tails() {
    let dir = stilra_test::Sandbox::new("exit");
    for i in 0..FILE_LIMIT {
        fs::write(dir.join(format!("{i}.trace")), []).unwrap();
    }

    let target = dir.join("next.trace");
    assert!(publish(dir.path(), &target, || Err(io::Error::other("full"))).is_err());
    for i in 0..FILE_LIMIT {
        assert!(dir.join(format!("{i}.trace")).exists());
    }

    publish(dir.path(), &target, || fs::write(&target, [])).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), FILE_LIMIT + 1); // also .lock
    assert!(target.exists());
}
