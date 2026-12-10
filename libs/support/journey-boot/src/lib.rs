//! Tier-2 journey harness: a handful of cases that boot the real binaries in a fresh bwrap
//! sandbox per case (boot, session, crash and restart, D-Bus services, real apps).
//!
//! Layers, bottom up:
//! - [`flags`]: the bwrap command line, each flag with its reason (`journey-boot flags`).
//! - [`sandbox`]: one sandbox per case, its host directories, and a teardown that proves no
//!   process of the case's pid namespace survives.
//! - [`agent`] / [`agent_client`]: the sandbox's first process, starting and signalling case
//!   processes for the harness, with per-process logs.
//! - [`session`]: private session and system buses, fakes, direct `stilra-session` boot on
//!   lavapipe, compositor crash and session restart.
//! - [`control`]: client of the compositor's test-only `stilra_test_control_v1` global.
//! - [`pilot`]: the pilot case.
//! - [`lock_idle`]: the compositor's idle lock and password unlock.
//! - [`greeter_login`]: greeter compositor, greetd login, session boot.
//!
//! Cases run from the `journey-boot` binary on the host (dev shell), not under `cargo test`:
//! the crate test sandbox (`scripts/dev/sandbox`) drops every capability, so a nested bwrap
//! cannot create its namespaces there.

pub mod agent;
pub mod agent_client;
pub mod appsmisc;
pub mod browser;
pub mod control;
pub mod dmabuf;
pub mod fifo;
pub mod flags;
pub mod gate;
pub mod greeter_login;
pub mod host;
pub mod lock_idle;
pub mod mako;
pub mod minijson;
pub mod pilot;
pub mod profgpu;
pub mod profgpu_checks;
pub mod profkey;
pub mod proflogs;
pub mod profperf;
pub mod ram;
pub mod ram_cli;
pub mod ram_extra;
pub mod ram_out;
pub mod ram_proc;
pub mod sandbox;
pub mod session;
pub mod session_env;
