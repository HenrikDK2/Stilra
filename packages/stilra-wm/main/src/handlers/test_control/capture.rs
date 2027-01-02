//! Frame captures a test client asks for.
use super::*;

/// The shown frame of the headless output as XRGB8888 in a sealed memfd.
pub(super) fn capture(state: &mut State, object: &StilraTestControlV1) {
    capture_after(state, object, 0);
}

/// Captures after `passes` draws of waiting for a frame of the output's size.
pub(super) fn capture_after(state: &mut State, object: &StilraTestControlV1, passes: u32) {
    let (width, height) = (state.w.max(0) as u32, state.h.max(0) as u32);

    let pixels = match state.dump_gpu() {
        Ok(Some(pixels)) => pixels,
        Ok(None) => state.frame.to_vec(),
        Err(error) => {
            object.unsupported("capture_frame".into(), format!("readback failed: {error}"));
            return;
        }
    };

    // A resize clears the frame until the next draw refills it at the new size.
    if pixels.len() != (width * height * 4) as usize
        && passes < RESIZE_PASSES
        && let Some(control) = control().as_mut()
    {
        control.resized_captures.push((object.clone(), passes));
        return;
    }

    let sent = stilra_sys::memory::anonymous_file().and_then(|mut file| {
        file.write_all(&pixels)?;
        stilra_sys::memory::seal(&file)?;
        Ok(file)
    });

    match sent {
        Ok(file) if pixels.len() == (width * height * 4) as usize => {
            use std::os::fd::AsFd;
            // wl_shm format 1: XRGB8888.
            object.frame(file.as_fd(), width, height, width * 4, 1);
        }
        Ok(_) => object.unsupported("capture_frame".into(), "frame size mismatch".into()),
        Err(error) => object.unsupported("capture_frame".into(), error.to_string()),
    }
}
