use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
};

const ROTATE_BYTES: u64 = 2 * 1024 * 1024;

pub(super) fn create_directory(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(path)
}

pub(super) fn open_at_launch(directory: &Path, name: &str) -> io::Result<File> {
    let base = directory.join(format!("{name}.log"));
    let lock = append_file(&directory.join(format!(".{name}.lock")))?;
    lock.lock()?;

    match fs::metadata(&base) {
        Ok(metadata) if metadata.len() > ROTATE_BYTES => rotate(&base)?,
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    append_file(&base)
}

pub(super) fn append<'a>(
    directory: &Path,
    name: &str,
    chunks: impl IntoIterator<Item = &'a [u8]>,
) -> io::Result<()> {
    let base = directory.join(format!("{name}.log"));
    // A separate inode serializes append and rotation across instances.
    let lock = append_file(&directory.join(format!(".{name}.lock")))?;
    lock.lock()?;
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
    let older = base.with_extension("log.1");

    match fs::rename(&older, base.with_extension("log.2")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        result => result?,
    }

    fs::rename(base, older)
}

fn append_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}
