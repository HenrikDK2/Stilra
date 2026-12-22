//! Host tool launchers preserve build isolation and validate cached executables. Real Cargo
//! fixtures exercise cache validity without building product crates or using the network. Every
//! test has a workspace of its own, so they run side by side and each has the full time limit.

#[path = "dev_launcher/compiler.rs"]
mod compiler;
#[path = "dev_launcher/contracts.rs"]
mod contracts;
#[path = "dev_launcher/corruption.rs"]
mod corruption;
#[path = "dev_launcher/files.rs"]
mod files;
#[path = "dev_launcher/native.rs"]
mod native;
#[path = "dev_launcher/shared.rs"]
mod shared;
#[path = "dev_launcher/support.rs"]
mod support;
#[path = "dev_launcher/validation.rs"]
mod validation;
#[path = "dev_launcher/warm.rs"]
mod warm;
#[path = "dev_launcher/workspace.rs"]
mod workspace;
