use super::*;
pub(super) fn bind(
    dir: &Path,
    command: &mut Command,
) -> io::Result<std::os::unix::net::UnixListener> {
    use std::os::unix::fs::PermissionsExt;
    let shim = dir.join("shim");
    fs::create_dir(&shim)?;
    let executable = shim.join("Xwayland");
    fs::write(&executable, include_bytes!("split_ready.py"))?;
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700))?;
    let path = env::var_os("PATH").unwrap();
    let real = env::split_paths(&path)
        .map(|p| p.join("Xwayland"))
        .find(|p| p.is_file())
        .unwrap();
    command.env("WM_REAL_XWAYLAND", real).env(
        "PATH",
        env::join_paths(std::iter::once(shim).chain(env::split_paths(&path))).unwrap(),
    );
    std::os::unix::net::UnixListener::bind(dir.join("ready-sync"))
}
