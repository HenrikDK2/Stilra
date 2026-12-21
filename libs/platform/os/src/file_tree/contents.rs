//! Copies the bytes of one open file, leaving its holes unwritten.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::MetadataExt,
};

use super::CopyOptions;

/// A hole costs almost nothing where holes exist, but FAT writes its zeros.
const HOLE_CHUNKS: u64 = 64;

/// Copy `input` from its start into the empty file `output`.
///
/// `checkpoint` receives the bytes covered since the last call, holes included, and may
/// stop the copy.
pub fn copy_contents(
    input: &mut File,
    output: &mut File,
    options: &CopyOptions,
    checkpoint: &impl Fn(u64) -> io::Result<()>,
) -> io::Result<()> {
    let metadata = input.metadata()?;
    let chunk = options.chunk_bytes();
    // Some files report no size at all, and only reading to the end shows their contents.
    let sparse = options.keep_holes
        && metadata.blocks().saturating_mul(512) < metadata.len()
        && stilra_sys::fs::next_data(input, 0).is_ok();

    if sparse {
        copy_stored(input, output, chunk, checkpoint)?;
    } else {
        input.rewind()?;
        copy_range(input, output, u64::MAX, chunk, checkpoint)?;
    }

    checkpoint(0)
}

fn copy_stored(
    input: &mut File,
    output: &mut File,
    chunk: u64,
    checkpoint: &impl Fn(u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut covered = 0;

    loop {
        // Read the length first: bytes appended after this must not be taken for a hole.
        let length = input.metadata()?.len();
        let Some(data) = stilra_sys::fs::next_data(input, covered)? else {
            return extend(output, covered, length, chunk, checkpoint);
        };

        extend(output, covered, data.start, chunk, checkpoint)?;
        input.seek(SeekFrom::Start(data.start))?;
        output.seek(SeekFrom::Start(data.start))?;
        let wanted = data.end - data.start;

        if copy_range(input, output, wanted, chunk, checkpoint)? < wanted {
            // The source was cut short while it was being copied.
            return Ok(());
        }

        covered = data.end;
    }
}

fn copy_range(
    input: &mut File,
    output: &mut File,
    wanted: u64,
    chunk: u64,
    checkpoint: &impl Fn(u64) -> io::Result<()>,
) -> io::Result<u64> {
    let mut total = 0;

    while total < wanted {
        let copied = io::copy(&mut (&mut *input).take(chunk.min(wanted - total)), output)?;

        if copied == 0 {
            break;
        }

        checkpoint(copied)?;
        total += copied;
    }

    Ok(total)
}

fn extend(
    output: &mut File,
    from: u64,
    to: u64,
    chunk: u64,
    checkpoint: &impl Fn(u64) -> io::Result<()>,
) -> io::Result<()> {
    let mut length = from;

    while length < to {
        let step = (to - length).min(chunk.saturating_mul(HOLE_CHUNKS));

        // Some network folders accept only writes at the end of a file.
        if output.set_len(length + step).is_err() {
            write_zeros(output, length, step)?;
        }

        length += step;
        checkpoint(step)?;
    }

    Ok(())
}

fn write_zeros(output: &mut File, start: u64, count: u64) -> io::Result<()> {
    output.seek(SeekFrom::Start(start))?;
    io::copy(&mut io::repeat(0).take(count), output).map(drop)
}

#[cfg(test)]
mod tests;
