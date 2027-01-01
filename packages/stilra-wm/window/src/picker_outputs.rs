//! Tells share pickers which monitors exist and how they are set.

use stilra_protocols::server::share::wm_share_picker_v1::WmSharePickerV1;
use stilra_share_protocol::picker::{Output, OutputMode, Outputs};
use wayland_server::Resource;
use wm_state::State;

pub fn sync(sent: &mut Outputs, state: &State, pickers: &[WmSharePickerV1]) -> bool {
    let mut changed = false;
    sent.retain(|known| {
        let present = state.outputs.iter().any(|output| output.name == known.name);

        if !present {
            for picker in pickers {
                picker.output_removed(known.name.clone());
            }

            changed = true;
        }

        present
    });

    for output in &state.outputs {
        let rect = output.logical_rect();
        let mode = OutputMode {
            x: rect.x,
            y: rect.y,
            width: rect.w as u32,
            height: rect.h as u32,
            scale: output.scale.units_120(),
            refresh_mhz: output.refresh_mhz as u32,
            hdr: output.hdr,
        };

        let transform = output.transform as u32;

        if sent
            .named(&output.name)
            .is_some_and(|known| known.mode == mode && known.transform == transform)
        {
            continue;
        }

        for picker in pickers {
            picker.output(
                output.name.clone(),
                mode.x,
                mode.y,
                mode.width,
                mode.height,
                mode.scale,
                mode.refresh_mhz,
                mode.hdr.into(),
            );

            if picker.version() >= 4 {
                picker.output_transform(output.name.clone(), transform);
            }
        }

        sent.set(Output {
            name: output.name.clone(),
            mode,
            transform,
        });
        changed = true;
    }

    changed
}
