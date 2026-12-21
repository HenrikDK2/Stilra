//! Copies the bytes of one open file, leaving its holes unwritten.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    os::unix::fs::MetadataExt,
};

use super::CopyOptions;

/// A hole costs almost nothing where holes exist, but FAT writes its zeros.
const HOLE_CHUNKS: u64 = 64;
/// How far progress may run ahead of the drive while a copy is synchronized.
const UNSETTLED_CHUNKS: u64 = 8;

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
    // Some files report no size at all, and only reading to the end shows their contents.
    let sparse = options.keep_holes
        && metadata.blocks().saturating_mul(512) < metadata.len()
        && stilra_sys::fs::next_data(input, 0).is_ok();

    if sparse {
        copy_stored(input, output, options, checkpoint)?;
    } else {
        input.rewind()?;
        copy_range(input, output, 0..u64::MAX, options, checkpoint)?;
    }

    checkpoint(0)
}

fn copy_stored(
    input: &mut File,
    output: &mut File,
    options: &CopyOptions,
    checkpoint: &impl Fn(u64) -> io::Result<()>,
) -> io::Result<()> {
    let chunk = options.chunk_bytes();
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

        if copy_range(input, output, data.clone(), options, checkpoint)? < data.end {
            // The source was cut short while it was being copied.
            return Ok(());
        }

        covered = data.end;
    }
}

/// Copy until `range` or the input ends, and return the position reached.
fn copy_range(
    input: &mut File,
    output: &mut File,
    range: Range<u64>,
    options: &CopyOptions,
    checkpoint: &impl Fn(u64) -> io::Result<()>,
) -> io::Result<u64> {
    let chunk = options.chunk_bytes();
    let mut end = range.start;

    while end < range.end {
        let copied = io::copy(&mut (&mut *input).take(chunk.min(range.end - end)), output)?;

        if copied == 0 {
            break;
        }

        if options.sync() {
            settle(output, end..end + copied, chunk)?;
        }

        checkpoint(copied)?;
        end += copied;
    }

    Ok(end)
}

/// Send new bytes to the drive and wait for older ones. Otherwise a slow drive receives
/// most of the file in the final flush, which shows no progress and cannot be cancelled.
fn settle(output: &File, written: Range<u64>, chunk: u64) -> io::Result<()> {
    let settled = written
        .end
        .saturating_sub(chunk.saturating_mul(UNSETTLED_CHUNKS));
    stilra_sys::fs::start_writeback(output, written)?;

    if settled > 0 {
        stilra_sys::fs::await_writeback(output, 0..settled)?;
    }

    Ok(())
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
