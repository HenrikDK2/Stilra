use stilra_desktop_entries::{Children, Launch};

/// Hand the pending activation token to `launch`; without one the child gets none.
pub(super) fn pass_token(token: &mut Option<String>, launch: &mut Launch) -> Option<String> {
    let command = launch.command_mut();
    let token = token.take();

    match token.as_deref() {
        Some(token) => command
            .env("XDG_ACTIVATION_TOKEN", token)
            .env("DESKTOP_STARTUP_ID", token),
        None => command
            .env_remove("XDG_ACTIVATION_TOKEN")
            .env_remove("DESKTOP_STARTUP_ID"),
    };

    token
}

pub struct StartedProgram {
    pub pid: u32,
    pub app_id: String,
    pub token: Option<String>,
}

pub(super) fn start_tokened(
    children: &mut Children,
    token: &mut Option<String>,
    launch: &mut Launch,
) -> std::io::Result<StartedProgram> {
    let token = pass_token(token, launch);
    let pid = children.spawn(launch)?;
    let app_id = launch.id().into();
    Ok(StartedProgram { pid, app_id, token })
}
