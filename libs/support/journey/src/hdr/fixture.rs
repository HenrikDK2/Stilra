use std::path::PathBuf;
/// The compositor's user config file (`wm_journey::testing::Fixture::config_path`), in the case's
/// private config home.
pub(super) fn config_path() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .expect("XDG_CONFIG_HOME in the case environment")
        .join("stilra/config")
}

/// Writes `edid` as the fixture display the headless backend reads (boot and reload).
pub fn install_edid(edid: &[u8]) {
    let path = config_path().with_file_name("fixture.edid");
    std::fs::create_dir_all(path.parent().expect("config dir")).expect("config dir");
    std::fs::write(path, edid).expect("write fixture.edid");
}

/// `<target>/<profile>/examples/flow-client`, built with wm's tests.
pub(super) fn flow_client() -> PathBuf {
    let exe = std::env::current_exe().expect("test executable");

    exe.ancestors()
        .map(|dir| dir.join("examples/flow-client"))
        .find(|client| client.exists())
        .unwrap_or_else(|| panic!("no examples/flow-client above {}", exe.display()))
}
