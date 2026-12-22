//! `inspect`: print the ZeroTier networks this computer has joined. Read-only
//! and without arguments, so polkit allows it without a prompt. No service,
//! no token or a listener root does not own means an empty list.
use std::io::Write;
use stilra_samba_admin::{
    Error,
    local_api::{self, Networks},
    seen,
};

pub(super) fn run(args: &[String]) -> Result<(), Error> {
    if !args.is_empty() {
        return Err(Error::Invalid);
    }
    let list = match local_api::networks() {
        Networks::Listed(body) => seen::from_api(&body),
        Networks::Absent | Networks::Unreadable => Vec::new(),
    };
    let text = seen::encode(&list);
    std::io::stdout()
        .write_all(text.as_bytes())
        .map_err(|_| Error::Failed)
}
