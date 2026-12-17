//! Preparation state and Nix command counts with an isolated Nix command fixture; real Nix is
//! neither required nor timed.

mod launch_case;

#[path = "cloud_nix_prep/completion.rs"]
mod completion;
#[path = "cloud_nix_prep/failure.rs"]
mod failure;
#[path = "cloud_nix_prep/inputs.rs"]
mod inputs;
#[path = "cloud_nix_prep/support.rs"]
mod support;
