//! Send one bounded Samba password to the administrator-authorized helper.

use crate::Error;
use std::io;
use stilra_sys::{inherit, secret::SecretInput};

// smbpasswd -s reads each reply into a 256-byte fstring, including LF and NUL.
pub const MAX_BYTES: usize = 254;

fn submit(mut password: SecretInput) -> Result<io::PipeReader, Error> {
    if password.is_empty() || password.text().len() > MAX_BYTES {
        return Err(Error::Invalid);
    }

    // One small write before starting pkexec. No secret remains in the
    // editable field during authentication and the helper can require EOF.
    let (reader, mut writer) = io::pipe().map_err(|_| Error::Failed)?;
    password.submit(&mut writer).map_err(|_| Error::Failed)?;
    Ok(reader)
}

pub fn set(password: SecretInput) -> Result<(), Error> {
    let mut command = crate::command()?;
    command.arg("password").stdin(submit(password)?);
    inherit::new_session(&mut command);
    crate::result(command.status().map_err(|_| Error::Failed)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn only_a_single_bounded_line_enters_the_pipe() {
        let mut input = SecretInput::new(MAX_BYTES + 1);
        assert!(input.replace(0..0, "test-λ"));
        assert!(!input.push('\n'));
        let mut line = Vec::new();
        submit(input).unwrap().read_to_end(&mut line).unwrap();
        assert_eq!(line, "test-λ\n".as_bytes());

        assert!(matches!(submit(SecretInput::new(1)), Err(Error::Invalid)));
        let mut long = SecretInput::new(MAX_BYTES + 1);
        assert!(long.replace(0..0, &"a".repeat(MAX_BYTES + 1)));
        assert!(matches!(submit(long), Err(Error::Invalid)));
    }
}
