use stilra_desktop_entries::Launch;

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
