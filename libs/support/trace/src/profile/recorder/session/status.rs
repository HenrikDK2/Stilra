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
    if let Err(error) = fs::remove_file(partial)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }

    if fs::hard_link(source, partial).is_ok() {
        return fs::rename(partial, target).inspect_err(|_| super::cleanup(partial));
    }

    let mut file = stilra_sys::fs::open_regular(source)?;
    stilra_os_api::AtomicWrite::private(target).write_with(|out| {
        if io::copy(&mut file, out)? != recorded.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    })
}

/// Hard-link (else copy) every segment into `destination/session-segments` with an index, so
/// the profile zip carries the whole session while the originals keep rotating.
pub fn link_segments(destination: &Path) -> io::Result<usize> {
    let Some(shared) = SHARED.get().filter(|_| active()) else {
        return Ok(0);
    };

    let (segments, dir, pruned): (Vec<Segment>, _, _) = {
        let state = shared.state.lock().unwrap();
        if state.marker_dirty {
            return Err(io::Error::other("profile pruning history not published"));
        }

        (
            state.segments.clone(),
            state.dir.clone(),
            state.pruned_segments > 0,
        )
    };

    let target = destination.join("session-segments");
    fs::create_dir_all(&target)?;
    let mut index = String::from("[");
    let mut linked = 0;

    for segment in &segments {
        let name = segment
            .path
            .file_name()
            .ok_or_else(|| io::Error::other("missing segment name"))?;
        super::dump::read_segment(segment)?;
        place(&segment.path, &target.join(name))?;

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
    if pruned {
        place(&dir.join("pruned.json"), &target.join("pruned.json"))?;
    }

    super::write_atomic(&target.join("index.json"), index.as_bytes())?;

    Ok(linked)
}
