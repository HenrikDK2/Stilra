//! Host tool launchers preserve build isolation and validate cached executables. Real Cargo
//! fixtures exercise cache validity without building product crates or using the network.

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

#[test]
fn host_launchers_validate_current_inputs() {
    let mut fixture = support::Fixture::new();
    fixture.group("workspace");
    fixture.workspace();
    contracts::launch_contracts(&mut fixture);
    contracts::input_invalidation(&mut fixture);
    contracts::missing_inputs(&mut fixture);
    contracts::configuration_selection(&mut fixture);
    corruption::build_script_and_mutation(&mut fixture);
    corruption::registry_corruption(&mut fixture);
    validation::check(&mut fixture);
    compiler::check(&mut fixture);
    warm::check(&mut fixture);
    shared::check(&mut fixture);
    fixture.group("cleanup");
    fixture.end_group();
}
