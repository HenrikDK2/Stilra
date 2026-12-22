//! What a dump says about the session recording, and its segment files.
use super::{MAX_BYTES, SHARED, Segment, active};
use crate::profile::json_string;
use std::{
    fmt::Write as _,
    fs,
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::Path,
    sync::atomic::Ordering::Relaxed,
};

/// One JSON object: recording state, disk use, and the prune marker the report shows.
pub fn write_status(mut out: impl Write) -> io::Result<()> {
    let Some(shared) = SHARED.get().filter(|_| active()) else {
        return out.write_all(b"{\"enabled\":false}\n");
    };

    let state = shared.state.lock().unwrap();
    out.write_all(b"{\"enabled\":true,\"dir\":")?;
    json_string(&mut out, &state.dir.to_string_lossy())?;
    write!(
        out,
        ",\"cap_bytes\":{},\"disk_bytes\":{},\"segments\":{},\"compressed\":{},\
         \"ram_flush_bytes\":{},",
        MAX_BYTES.load(Relaxed).min(shared.cap_bytes),
        state.disk_bytes,
        state.segments.len(),
        stilra_sys_net::zstd::available(),
        shared.flush_bytes,
    )?;
    write!(
        out,
        "\"pruned_segments\":{},\"pruned_bytes\":{},\"pruned_before_ns\":{},",
        state.pruned_segments, state.pruned_bytes, state.pruned_before_ns,
    )?;

    writeln!(
        out,
        "\"dropped_blocks\":{},\"dropped_samples\":{},\"queued_bytes\":{}}}",
        state.dropped_blocks, state.dropped_samples, state.queued_bytes,
    )
}

/// Put `source` at `target` by hard link, else copy, replacing what an earlier dump left there.
fn place(source: &Path, target: &Path) -> io::Result<()> {
    let recorded = fs::metadata(source)?;

    // Writing through another name of the recorded file would truncate the recording.
    if fs::metadata(target)
        .is_ok_and(|there| (there.dev(), there.ino()) == (recorded.dev(), recorded.ino()))
    {
        return Ok(());
    }

    let mut partial = target.as_os_str().to_owned();
    partial.push(".partial");
    let partial = Path::new(&partial);
    // An interrupted dump may have left this name as a link to a recorded file.
    let _ = fs::remove_file(partial);
    let placed = fs::hard_link(source, partial)
        .or_else(|_| fs::copy(source, partial).map(drop))
        .and_then(|()| fs::rename(partial, target));

    if placed.is_err() {
        let _ = fs::remove_file(partial);
    }

    placed
}

/// Hard-link (else copy) every segment into `destination/session-segments` with an index, so
/// the profile zip carries the whole session while the originals keep rotating.
pub fn link_segments(destination: &Path) -> io::Result<usize> {
    let Some(shared) = SHARED.get().filter(|_| active()) else {
        return Ok(0);
    };

    let (segments, dir): (Vec<Segment>, _) = {
        let state = shared.state.lock().unwrap();
        (state.segments.clone(), state.dir.clone())
    };

    let target = destination.join("session-segments");
    fs::create_dir_all(&target)?;
    let mut index = String::from("[");
    let mut linked = 0;

    for segment in &segments {
        let Some(name) = segment.path.file_name() else {
            continue;
        };

        if place(&segment.path, &target.join(name)).is_err() {
            continue;
        }

        let _ = write!(
            index,
            "{}{{\"file\":{:?},\"first_ns\":{},\"last_ns\":{},\"samples\":{},\"bytes\":{}}}",
            if linked == 0 { "" } else { "," },
            name.to_string_lossy(),
            segment.first_ns,
            segment.last_ns,
            segment.samples,
            segment.bytes,
        );
        linked += 1;
    }

    index.push_str("]\n");
    fs::write(target.join("index.json"), index)?;
    let _ = place(&dir.join("pruned.json"), &target.join("pruned.json"));

    Ok(linked)
}
