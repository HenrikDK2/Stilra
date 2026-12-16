//! Display journeys in one test binary: HDR and colour, capture and device loss. One binary
//! per group keeps the link cost of the whole `wm` crate to a single copy; cases are named
//! `<file>::<case>`.

mod journey_capture_exclude;
mod journey_capture_requirements;
mod journey_device_loss_foreign;
mod journey_dumb_buffer;
mod journey_hdr_auto;
mod journey_hdr_capture;
mod journey_hdr_content;
mod journey_hdr_identity;
mod journey_hdr_mixed;
mod journey_hdr_mixed_tuned;
mod journey_hdr_parity;
mod journey_hdr_pointer;
mod journey_hdr_sdr_match;
mod journey_hdr_switch;
mod journey_hdr_veil;
mod journey_hdrb_pixels;
mod journey_hdrb_white;
