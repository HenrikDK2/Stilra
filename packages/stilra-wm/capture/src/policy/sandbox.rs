//! Clients of a `wp_security_context_v1` socket.

/// Who a sandboxed client says it is.
pub struct Sandbox {
    pub engine: String,
    pub app_id: String,
    pub instance_id: String,
}

impl Sandbox {
    /// `app=<id> engine=<name> instance=<id>` for the trace; `-` for unset.
    pub fn label(&self) -> String {
        let shown = |text: &str| {
            if text.is_empty() {
                "-".into()
            } else {
                text.to_owned()
            }
        };

        format!(
            "app={} engine={} instance={}",
            shown(&self.app_id),
            shown(&self.engine),
            shown(&self.instance_id)
        )
    }
}
