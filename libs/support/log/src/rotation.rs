use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const ROTATE_BYTES: u64 = 2 * 1024 * 1024;

pub(super) fn create_directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

// All cooperating writers and rotation use the same persistent inode.
// Never retain this lock on inherited stdout: an app can outlive its launcher.
fn rotation_lock(directory: &Path, name: &str) -> io::Result<File> {
    let lock = append_file(&directory.join(format!(".{name}.lock")))?;
    lock.lock()?;
    Ok(lock)
}

pub(super) fn open_at_launch(directory: &Path, name: &str) -> io::Result<File> {
    let base = directory.join(format!("{name}.log"));
    let _lock = rotation_lock(directory, name)?;

    match fs::metadata(&base) {
        Ok(metadata) if oversized(&metadata) => trim(&base)?,
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    append_file(&base)
}

/// Trims every log in `directory` that outgrew the limit while its programs run.
pub(super) fn trim_all(directory: &Path) -> io::Result<()> {
    let mut result = Ok(());

    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let base = entry.path();
        let name = entry.file_name();
        let Some(name) = name.to_str().and_then(|name| name.strip_suffix(".log")) else {
            continue;
        };

        if !oversized(&entry.metadata()?) {
            continue;
        }

        let trimmed = rotation_lock(directory, name).and_then(|_lock| {
            // Another process may have trimmed it before the lock was free.
            if oversized(&fs::metadata(&base)?) {
                trim(&base)?;
            }

            Ok(())
        });
        result = result.and(trimmed);
    }

    result
}

/// By the blocks in use: after a trim, a program that does not append leaves a hole.
fn oversized(metadata: &fs::Metadata) -> bool {
    metadata.is_file() && metadata.len().min(metadata.blocks() * 512) > ROTATE_BYTES
}

/// Keeps the end of `base` as its older file and empties `base` itself. Running programs hold
/// it open for appending: renamed away, it would grow without limit and unseen.
fn trim(base: &Path) -> io::Result<()> {
    trim_with(base, || Ok(()))
}

fn trim_with(base: &Path, after_copy: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let mut log = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(0o400000)
        .open(base)?;
    let len = log.metadata()?.len();
    let start = len.saturating_sub(ROTATE_BYTES);
    log.seek(SeekFrom::Start(start))?;
    let temp = base.with_extension(format!("log.{}.tmp", std::process::id()));
    let mut tail = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let publish = || {
        let copied = io::copy(&mut (&log).take(len - start), &mut tail)?;
        if copied != len - start {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }

        tail.sync_all()?;
        after_copy()?;
        // Do not cycle out retained evidence on every retry of a growing file.
        if log.metadata()?.len() != len {
            return fs::remove_file(&temp);
        }

        fs::rename(&temp, shift(base)?)?;
        // Recheck after publication. An inherited raw descriptor can still
        // append between this final observation and the truncate syscall.
        if log.metadata()?.len() == len {
            log.set_len(0)?;
        }
        Ok(())
    };
    publish().inspect_err(|_| {
        if let Err(e) = fs::remove_file(&temp)
            && e.kind() != io::ErrorKind::NotFound
        {
            eprintln!("remove {}: {e}", temp.display());
        }
    })
}

pub(super) fn append<'a>(
    directory: &Path,
    name: &str,
    chunks: impl IntoIterator<Item = &'a [u8]>,
) -> io::Result<()> {
    let base = directory.join(format!("{name}.log"));
    // A separate inode serializes append and rotation across instances.
    let _lock = rotation_lock(directory, name)?;
    let file = append_file(&base)?;
    let mut size = file.metadata()?.len();
    let mut writer = BufWriter::new(file);

    for chunk in chunks {
        let length = chunk.len() as u64;
        debug_assert!(length <= ROTATE_BYTES);

        if size + length > ROTATE_BYTES {
            writer.flush()?;
            rotate(&base)?;
            writer = BufWriter::new(append_file(&base)?);
            size = 0;
        }

        writer.write_all(chunk)?;
        size += length;
    }

    writer.flush()
}

fn rotate(base: &Path) -> io::Result<()> {
    fs::rename(base, shift(base)?)
}

/// Makes room for a new older file and returns its path.
fn shift(base: &Path) -> io::Result<PathBuf> {
    let older = base.with_extension("log.1");

    match fs::rename(&older, base.with_extension("log.2")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(older),
    }
}

fn append_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .custom_flags(0o400000) // Linux O_NOFOLLOW
        .mode(0o600)
        .open(path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    const LINE: &[u8] = b"0123456789abcde\n";

    struct Logs(PathBuf);

    impl Logs {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("stilra-{name}-{}", std::process::id()));
            create_directory(&path).unwrap();
            Self(path)
        }

        fn size(&self, name: &str) -> u64 {
            fs::metadata(self.0.join(name)).map_or(0, |metadata| metadata.len())
        }
    }

    impl Drop for Logs {
        fn drop(&mut self) {
            let _ok = fs::remove_dir_all(&self.0).is_ok();
        }
    }

    fn write_mib(log: &mut File, mib: usize) {
        let block = LINE.repeat((1 << 20) / LINE.len());
        for _ in 0..mib {
            log.write_all(&block).unwrap();
        }
    }

    #[test]
    fn structured_append_holds_the_rotation_lock_until_flushed() {
        let logs = Logs::new("log-serialize");
        let competitor = append_file(&logs.0.join(".editor.lock")).unwrap();
        let chunks = std::iter::once_with(|| {
            assert!(matches!(
                competitor.try_lock(),
                Err(fs::TryLockError::WouldBlock)
            ));
            b"written".as_slice()
        });
        append(&logs.0, "editor", chunks).unwrap();
        competitor.try_lock().unwrap();
        assert_eq!(fs::read(logs.0.join("editor.log")).unwrap(), b"written");
    }

    #[test]
    fn the_output_of_a_running_app_stays_bounded_and_goes_on() {
        let logs = Logs::new("log-trim");
        let mut log = open_at_launch(&logs.0, "editor").unwrap();

        for _ in 0..4 {
            write_mib(&mut log, 10);
            log.write_all(b"the end\n").unwrap();
            trim_all(&logs.0).unwrap();
        }

        let total: u64 = ["editor.log", "editor.log.1", "editor.log.2"]
            .map(|name| logs.size(name))
            .iter()
            .sum();
        assert!(total <= 3 * ROTATE_BYTES, "{total} bytes kept");
        let kept = fs::read(logs.0.join("editor.log.1")).unwrap();
        assert!(kept.ends_with(b"\nthe end\n"), "the newest output is kept");

        log.write_all(b"still here\n").unwrap();
        let now = fs::read(logs.0.join("editor.log")).unwrap();
        assert_eq!(now, b"still here\n");
    }

    #[test]
    fn a_second_launch_never_hides_the_file_the_first_still_writes() {
        let logs = Logs::new("log-relaunch");
        let mut first = open_at_launch(&logs.0, "editor").unwrap();

        for _ in 0..3 {
            write_mib(&mut first, 3);
            open_at_launch(&logs.0, "editor").unwrap();
        }

        first.write_all(b"first\n").unwrap();
        assert_eq!(
            fs::read(logs.0.join("editor.log")).unwrap(),
            b"first\n",
            "the first instance writes to the current file"
        );
    }

    #[test]
    fn append_during_copy_survives_and_writer_continues() {
        let logs = Logs::new("log-race");
        let mut writer = open_at_launch(&logs.0, "editor").unwrap();
        write_mib(&mut writer, 3);
        let path = logs.0.join("editor.log");
        let older = path.with_extension("log.1");
        fs::write(&older, b"prior evidence").unwrap();
        let mut inherited = writer.try_clone().unwrap();
        trim_with(&path, || inherited.write_all(b"marker\n")).unwrap();
        writer.write_all(b"later\n").unwrap();
        assert!(fs::read(&path).unwrap().ends_with(b"marker\nlater\n"));
        assert_eq!(fs::read(&older).unwrap(), b"prior evidence");

        trim_all(&logs.0).unwrap();
        assert!(fs::read(&older).unwrap().ends_with(b"marker\nlater\n"));
        inherited.write_all(b"continued\n").unwrap();
        assert_eq!(fs::read(path).unwrap(), b"continued\n");
    }

    #[test]
    fn small_logs_and_holes_are_left_alone() {
        let logs = Logs::new("log-small");
        let mut log = open_at_launch(&logs.0, "editor").unwrap();
        write_mib(&mut log, 1);
        let hole = append_file(&logs.0.join("hole.log")).unwrap();
        hole.set_len(100 << 20).unwrap();
        trim_all(&logs.0).unwrap();

        assert_eq!(logs.size("editor.log"), 1 << 20);
        assert_eq!(logs.size("hole.log"), 100 << 20);
        assert_eq!(logs.size("editor.log.1"), 0);
    }
}
