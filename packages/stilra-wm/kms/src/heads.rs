//! Several monitors on one card, decided without a device: which CRTC and planes drive
//! each connector ([`routes`]) and which modes a refused monitor tries next ([`ladder`]).

pub mod ladder;
pub mod routes;
