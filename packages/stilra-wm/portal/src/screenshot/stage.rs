//! Capture steps of a screenshot job: topology, still session, pool, frame,
//! file.
use super::{
    Env, Outcome, Screenshots,
    job::{Origin, Stage},
};

use crate::permissions::grants::source::{Options, Selection, Source};
use crate::slot::SlotPixels;
use wm_portal_capture::resolve;
use wm_portal_core::capture::{CaptureEvent, CaptureSource, Key, Topology, WmRequest, memory};

use std::{io, os::fd::OwnedFd};
use stilra_image::Image;

/// Cursor mode hint for `resolve`; stills never show the cursor.
const CURSOR_HIDDEN: u32 = 1;

/// Slots of the still pool: the protocol minimum, only the first is armed.
const POOL_SLOTS: u32 = 2;

/// What one event did to a job.
enum Step {
    Continue,
    Frame(Image),
    Fail,
}

impl Screenshots {
    /// A wm capture event for a screenshot job.
    pub fn capture_event(
        &mut self,
        key: Key,
        event: CaptureEvent,
        env: &mut Env,
    ) -> io::Result<()> {
        let Some(job) = self.jobs.iter_mut().find(|job| job.key == key) else {
            return Ok(());
        };

        let copy = job.origin.copies();
        let color = matches!(job.origin, Origin::Color { .. });
        let step = step(job, event, env.requests);

        match step {
            Step::Continue => Ok(()),
            Step::Fail => self.finish(key, Outcome::Failed, env),
            Step::Frame(image) if color => {
                self.frame_to_picker(key, image, env);

                Ok(())
            }
            Step::Frame(image) => {
                job.stage = Stage::Saving;

                match self.saver.start(key, image, copy) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        stilra_log::warn!("app", "wm-portal: screenshot not started: {error}");
                        self.finish(key, Outcome::Failed, env)
                    }
                }
            }
        }
    }

    /// Worker threads finished: answer their jobs.
    pub fn saved(&mut self, env: &mut Env) -> io::Result<()> {
        let mut finished = Vec::new();

        self.saver.take(&mut finished);

        for done in finished {
            let key = done.key;

            if !self.owns_key(key) {
                continue;
            }

            let outcome = match done.publish() {
                Ok(path) => Outcome::Saved(stilra_os::file_uri::encode(&path)),
                Err(error) => {
                    stilra_log::warn!("app", "wm-portal: screenshot not saved: {error}");
                    Outcome::Failed
                }
            };

            self.finish(key, outcome, env)?;
        }

        Ok(())
    }
}

fn step(job: &mut super::job::Job, event: CaptureEvent, requests: &mut Vec<WmRequest>) -> Step {
    let key = job.key;

    match (&job.stage, event) {
        // The capture session was stopped; its last events mean nothing.
        (Stage::Choosing | Stage::Saving, _) => Step::Continue,
        (Stage::Locating(selection), CaptureEvent::Topology(topology)) => {
            let Some(source) = resolve_source(selection.as_ref(), &topology) else {
                return Step::Fail;
            };

            requests.push(WmRequest::CreateStill {
                key,
                source,
                app_id: job.app_id.clone(),
            });
            job.stage = Stage::Negotiating;

            Step::Continue
        }
        (
            _,
            CaptureEvent::Constraints {
                max_width,
                max_height,
                ..
            },
        ) => {
            job.offer.max_width = max_width;
            job.offer.max_height = max_height;

            Step::Continue
        }
        (_, CaptureEvent::Format { fourcc }) => {
            job.offer.fourcc.get_or_insert(fourcc);

            Step::Continue
        }
        (Stage::Negotiating, CaptureEvent::Done { serial }) => {
            let Some(fourcc) = job.offer.fourcc else {
                return Step::Fail;
            };

            requests.push(WmRequest::BufferPool {
                key,
                serial,
                slots: POOL_SLOTS,
                fourcc,
                modifiers: Vec::new(),
                memory: memory::MEMFD,
                max_width: job.offer.max_width,
                max_height: job.offer.max_height,
            });
            job.stage = Stage::Pooling;

            Step::Continue
        }
        (
            Stage::Pooling,
            CaptureEvent::SlotMemfd {
                slot: 0,
                fd,
                offset,
                stride,
                size,
            },
        ) => {
            job.slot = map_slot(&fd, offset, stride, size);
            match job.slot {
                Some(_) => Step::Continue,
                None => Step::Fail,
            }
        }
        (Stage::Pooling, CaptureEvent::PoolDone { .. }) => {
            if job.slot.is_none() {
                return Step::Fail;
            }

            requests.push(WmRequest::Capture { key, slot: 0 });
            job.stage = Stage::Capturing;

            Step::Continue
        }
        (
            Stage::Capturing,
            CaptureEvent::Ready {
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                ..
            },
        ) => {
            let image = job
                .slot
                .take()
                .and_then(|slot| slot.read_crop(crop_x, crop_y, crop_width, crop_height));

            image.map_or(Step::Fail, Step::Frame)
        }
        (
            _,
            CaptureEvent::Stopped { .. }
            | CaptureEvent::AllocFailed
            | CaptureEvent::CaptureFailed { .. },
        ) => Step::Fail,
        _ => Step::Continue,
    }
}

/// Maps the still's slot; `None` (logged) when wm's numbers do not fit it.
fn map_slot(fd: &OwnedFd, offset: u32, stride: u32, size: u32) -> Option<SlotPixels> {
    const MAX_SCREENSHOT_SLOT_BYTES: usize = 256 * 1024 * 1024;

    SlotPixels::map(fd, offset, stride, size, MAX_SCREENSHOT_SLOT_BYTES)
        .inspect_err(|error| {
            stilra_log::warn!("app", "wm-portal: screenshot slot not mapped: {error}");
        })
        .ok()
}

/// The wm source of the picker's choice, or of the output in use without one.
fn resolve_source(selection: Option<&Selection>, topology: &Topology) -> Option<CaptureSource> {
    let output_in_use = || {
        let output = topology.outputs.named(&topology.focused);

        output
            .or_else(|| topology.outputs.first())
            .map(|output| Selection {
                source: Source::Output {
                    name: output.name.clone(),
                },
                options: Options::default(),
            })
    };

    let selection = selection.cloned().or_else(output_in_use)?;

    resolve::resolve(&selection, CURSOR_HIDDEN, topology).map(|resolved| resolved.source)
}
