use crate::CommandSocket;
use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::{
        fs::{FileTypeExt, OpenOptionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    time::Duration,
};

/// Run a CLI with arguments after the program name. Report failures through stderr.
pub fn cli(name: &str, run: impl FnOnce(env::ArgsOs) -> Result<(), Box<dyn std::error::Error>>) {
    let mut args = env::args_os();
    args.next();

    crate::command(name, || run(args))
}

impl CommandSocket {
    /// Forward one UTF-8 command to the owner, or return the socket for a new owner.
    /// The caller handles the initial command when this function returns Some.
    pub fn claim(path: impl AsRef<Path>, command: &str) -> io::Result<Option<Self>> {
        let path = path.as_ref();

        if command.len() > super::command_socket::MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "command exceeds 64 KiB",
            ));
        }

        let mut guard_name = OsString::from(path);
        guard_name.push(".lock");
        let guard = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(guard_name)?;
        guard.lock()?;

        match UnixStream::connect(path) {
            Ok(mut peer) => {
                peer.set_write_timeout(Some(Duration::from_millis(200)))?;
                peer.write_all(command.as_bytes())?;
                return Ok(None);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                if !fs::symlink_metadata(path)?.file_type().is_socket() {
                    return Err(error);
                }

                fs::remove_file(path)?;
            }
            Err(error) => return Err(error),
        }

        let listener = UnixListener::bind(path)?;
        let mut socket = Self::new(listener)?;
        socket.path = Some(PathBuf::from(path));

        Ok(Some(socket))
    }
}
