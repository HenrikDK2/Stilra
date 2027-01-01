//! Idle values the compositor stores: the policy stages ([`stage`]) and the darkness of the
//! dim stage ([`veil`]). `wm-session` re-exports both.

pub mod stage;
pub mod veil;
