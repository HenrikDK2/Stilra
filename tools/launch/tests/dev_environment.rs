//! Command-count and state tests of the developer wrapper, not measurements of real Nix startup.

mod launch_case;

#[path = "dev_environment/cache.rs"]
mod cache;
#[path = "dev_environment/concurrency.rs"]
mod concurrency;
#[path = "dev_environment/failure.rs"]
mod failure;
#[path = "dev_environment/inputs.rs"]
mod inputs;
#[path = "dev_environment/support.rs"]
mod support;
