//! Several monitors on one card. Decided without a device: which CRTC and planes drive each
//! connector ([`routes`]), which modes a refused monitor tries next ([`ladder`]), which
//! monitor a connector shows ([`known`]), which screens a closed lid hides ([`lid`]), when a burst of hotplug events is over
//! ([`settle`]) and when a missing monitor counts as unplugged ([`absence`]). On the card:
//! asking monitors what they are ([`probe`]) and turning them off ([`off`]).

pub mod absence;
pub mod known;
pub mod ladder;
pub mod lid;
pub mod off;
pub mod probe;
pub mod routes;
pub mod settle;
