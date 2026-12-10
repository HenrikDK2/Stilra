//! `session.json`: renderer, outputs and recording loss.
use crate::State;
use std::io::{self, Write};
use stilra_trace::profile;

pub(super) fn metadata(
    out: &mut impl Write,
    state: &State,
    recording: &profile::Pending,
) -> io::Result<()> {
    let renderer = if state.render.gpu.is_some() {
        "vulkan"
    } else {
        "software"
    };
    write!(
        out,
        r#"{{"version":1,"renderer":"{renderer}","dropped_events":{},"overwritten_events":{},"#,
        recording.dropped(),
        recording.overwritten()
    )?;
    let shm_import = state.render.gpu.as_ref().map_or_else(
        || "copy (software renderer)".into(),
        |gpu: &crate::gpu::Renderer| gpu.core.shm_import_report(),
    );
    out.write_all(br#""shm_import":"#)?;
    profile::json_string(out, &shm_import)?;
    out.write_all(b",")?;
    out.write_all(br#""outputs":["#)?;

    for (index, output) in state.outputs.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        write!(out, r#"{{"id":{},"name":"#, output.id)?;
        profile::json_string(out, &output.name)?;
        let (width, height) = output.native_size();
        write!(
            out,
            r#","width":{width},"height":{height},"refresh_mhz":{},"scale":{}}}"#,
            output.refresh_mhz,
            output.scale.factor()
        )?;
    }

    out.write_all(b"]")?;

    if let Some(color) = &state.render.output_color {
        write!(
            out,
            r#","output_color":{{"white":{},"white_source":"{}"}}"#,
            color.description.luminance.reference_white,
            color.white_source.as_str()
        )?;
    }

    writeln!(out, "}}")
}
