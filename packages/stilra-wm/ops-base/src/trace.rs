//! Frame instants read from `State`.

use wayland_server::Resource;
use wm_trace_model::Event;

/// Trace behaviour of the compositor.
pub trait TraceState {
    fn trace_frame(&mut self, output: Option<u32>, sequence: u64, awaits_flip: bool);
}

impl TraceState for wm_state::State {
    fn trace_frame(&mut self, output: Option<u32>, sequence: u64, awaits_flip: bool) {
        if stilra_trace::profile::enabled() {
            if output.is_none() && !awaits_flip {
                stilra_trace::profile::instant!("headless-composited", [sequence, 0, 0, 0]);
            }

            for head in self
                .outputs
                .iter()
                .filter(|head| output.is_none_or(|id| id == head.id))
            {
                for surface in self
                    .surfaces
                    .iter()
                    .filter(|surface| surface.entered & wm_state::output_bit(head.id) != 0)
                {
                    stilra_trace::profile::instant!(
                        "frame-surface",
                        [
                            sequence,
                            u64::from(head.id),
                            u64::from(surface.id),
                            surface.commit_generation,
                        ]
                    );

                    stilra_trace::profile::observe(false, || {
                        let client = surface.obj.client()?;
                        let origin = client.get_data::<wm_capture::policy::Origin>()?;
                        Some((
                            "surface-owner",
                            [
                                u64::from(surface.id),
                                origin.pid.map_or(0, u64::from),
                                origin.process_start_ticks.unwrap_or(u64::MAX),
                                0,
                            ],
                        ))
                    });
                }

                stilra_trace::profile::instant!(
                    "output-frame",
                    [
                        sequence,
                        u64::from(head.id),
                        head.refresh_period_ns(),
                        u64::from(awaits_flip),
                    ]
                );
            }
        }

        self.trace.push_quiet(Event::Number("frame", sequence));
    }
}
