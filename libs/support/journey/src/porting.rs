//! How to port a Python journey case to this harness.
//!
//! The three pilots are the reference: `packages/launcher/stilra-seek/tests/
//! journey_placement.rs` (an app child process, layer surface, typing, exit),
//! `packages/file-manager/files/tests/journey_grid_names.rs` (an app with a private
//! fixture folder, region pixel checks) and `packages/wm/wm/tests/journey_move_trails.rs`
//! (an in-process test client, raw pointer input, a per-frame check).
//!
//! # 1. File and metadata
//! One case per `#[test]` in `<package>/tests/journey_<topic>.rs`, the package being
//! the one the case protects. Add `stilra-journey` (and `stilra-sys`, so
//! `--features stilra-sys/virtual-time` resolves) as dev-dependencies. Declare a
//! [`Meta`](crate::Meta) const and list it in `catalog!`:
//!
//! ```text
//! const SEEK_PLACEMENT: Meta = Meta {
//!     name: "seek_placement",                       // = the test function name
//!     risk: "Seek opens off its quarter-down place, ...", // the failure it catches
//!     doc: "docs/behavior/behavior-capture.md#seek", // checked: file and heading exist
//!     paths: &["packages/launcher/stilra-seek", "libs/toolkit/ui"], // checked: exist
//!     clock: Clock::Virtual,
//!     full_suite_only: false,
//!     replaces: "scripts/journey/seek.py placement (case launcher)",
//! };
//! stilra_journey::catalog!(SEEK_PLACEMENT);
//! ```
//!
//! # 2. Body
//! `stilra_journey::run(&META, Options { config, ..Options::default() }, |journey| ..)`
//! boots a private HOME/XDG, the compositor (animations off plus `config`) and the
//! virtual clock. `journey` derefs to the fixture, so every [`Control`](crate::Control)
//! query and input is a method on it (import `Control`):
//!
//! ```text
//! let seek = journey.launch(env!("CARGO_BIN_EXE_stilra-seek"), &[]); // child app
//! let client = journey.add_client();                    // in-process test client
//! journey.client(client).create_window("trails", 0x30_40_50);
//! journey.until("Seek to map its layer", |j| j.layer("stilra-seek").is_some());
//! journey.until("the window to float", |j| j.window("trails").floating);
//! journey.key("Super+t");  journey.text("8*8");         // US layout, settles
//! journey.input(Input::PointerTo { x, y });             // raw Control input
//! journey.frames(1);                                    // one idle-acked frame
//! let frame = journey.until_frame("Seek to draw", |f| frame::changed(f, &before, 0).is_some());
//! assert!(journey.until_exit(seek), "Seek exits cleanly on Escape");
//! ```
//!
//! Never sleep and never read real time: wait with `until`/`until_frame` on the state
//! or pixels the Python case polled for. A wait fails after 4 s of virtual time with
//! a `timeout` shot under `<target>/journey-shots/<case>/`; `journey.shot(name)` adds
//! more. Python `pixel()` checks map to [`Pixels`](crate::Pixels) (`mean`, `count`,
//! `uniform`, `rows_with_run`) and [`frame`](crate::frame) (`changed`,
//! `max_difference`, `bands`) with per-channel tolerances; restrict regions so
//! unrelated chrome in the same colour cannot match.
//!
//! # 3. Planted-fault rule
//! A port is accepted only when it fails on a planted product fault that its Python
//! original also catches: break the behaviour in product code (not the test), show
//! the Rust case failing with its own assertion message, show the Python case failing
//! via `just break-check <case> -- <patch>`, then revert. Record both in the commit
//! body together with 20/20 passes (`--stress-count 20`) and the per-case ms.
//! Keep the Python case until the lead retires it.
