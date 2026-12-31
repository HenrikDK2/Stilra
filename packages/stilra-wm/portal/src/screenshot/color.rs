//! PickColor: the picker covers an output with a loupe, wm captures that
//! output as one still, the click reads a pixel of the still.
//!
//! The overlay opens first, so its output is known; the capture then runs the
//! screenshot pipeline and goes to the picker instead of a file. wm streams
//! are SDR sRGB, so HDR outputs arrive tone-mapped.
use super::{
    Env, Screenshots,
    job::{Origin, Stage},
};

use crate::permissions::grants::source::{Options, Selection, Source};
use crate::picker::{PickKind, PickRequest};
use crate::screencast::response_other;
use wm_portal_core::capture::{Key, WmRequest, reason};

use std::io;
use stilra_color::Rgba;
use stilra_dbus::{Message, Value};
use stilra_image::Image;

impl Screenshots {
    pub(super) fn pick_color(
        &mut self,
        call: &Message,
        handle: &str,
        app_id: &str,
        env: &mut Env,
    ) -> io::Result<()> {
        if !env.wm {
            return env.bus.send(response_other(call));
        }

        let origin = Origin::Color {
            call: Box::new(call.clone()),
            handle: handle.into(),
        };

        let key = self.new_job(origin, app_id.into(), Stage::Picking);

        env.picker.open(PickRequest {
            ticket: key,
            kind: PickKind::Color,
            app_id: app_id.into(),
            types: 0,
            preselect: None,
            remember: false,
        });

        Ok(())
    }

    /// Color overlays that came up: capture the output each one covers.
    pub fn views(&mut self, views: Vec<(Key, String)>, env: &mut Env) -> io::Result<()> {
        for (key, output) in views {
            // perf-ok: security-sensitive path
            let waiting = self.jobs.iter().any(|job| {
                job.key == key
                    && matches!(job.origin, Origin::Color { .. })
                    && matches!(job.stage, Stage::Picking)
            });

            if waiting {
                let selection = Selection {
                    source: Source::Output { name: output },
                    options: Options::default(),
                };

                self.locate(key, Some(selection), env)?;
            }
        }

        Ok(())
    }

    /// The frame of a color job's output: the picker takes over from here.
    pub(super) fn frame_to_picker(&mut self, key: Key, frame: Image, env: &mut Env) {
        let Some(job) = self.jobs.iter_mut().find(|job| job.key == key) else {
            return;
        };

        job.stage = Stage::Choosing;

        // The pixels are read; the capture session is no longer needed.
        env.requests.push(WmRequest::Stop {
            key,
            reason: reason::CLIENT,
        });
        env.picker.show_frame(key, frame);
    }
}

/// The `color` result of a PickColor response: `(ddd)`, each 0.0 to 1.0.
pub(super) fn color_results(color: Rgba) -> Vec<(String, Value)> {
    let channel = |value: u8| Value::Double(f64::from(value) / 255.0);

    vec![(
        "color".to_owned(),
        Value::Struct(vec![
            channel(color.red),
            channel(color.green),
            channel(color.blue),
        ]),
    )]
}
