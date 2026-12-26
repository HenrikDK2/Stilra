use crate::CommandSocket;
use std::{
    env,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::{
        fs::{FileTypeExt, OpenOptionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    time::Duration,
};

/// Write a diagnostic on stderr with the same prefix as CLI failures.
pub fn log(name: &str, message: impl std::fmt::Display) {
    if stilra_log::initialized() {
        stilra_log::warn!("app", "{name}: {message}");
    } else {
        eprintln!("{name}: {message}");
    }
}

/// Run a CLI with arguments after the program name. Report failures through stderr.
pub fn cli(name: &str, run: impl FnOnce(env::ArgsOs) -> Result<(), std::io::Error>) {
    let mut args = env::args_os();
    args.next();

    crate::command(name, || run(args))
}

/// Parse CLI words, report usage errors with status 2, and run a typed command.
pub fn command_cli<C, E: std::fmt::Display>(
    name: &str,
    usage: &str,
    parse: impl FnOnce(&[String]) -> Result<C, E>,
    run: impl FnOnce(C) -> Result<(), std::io::Error>,
) {
    let words = command_words(env::args_os().skip(1), name, usage);
    let command = crate::usage_or_exit(name, usage, parse(&words));
    crate::command(name, || run(command));
}

fn command_words(args: impl IntoIterator<Item = OsString>, name: &str, usage: &str) -> Vec<String> {
    crate::usage_or_exit(
        name,
        usage,
        args.into_iter()
            .map(|word| word.into_string().map_err(|_| "expected a UTF-8 argument"))
            .collect::<Result<_, _>>(),
    )
}

impl CommandSocket {
    pub(super) fn guard(path: &Path) -> io::Result<fs::File> {
        let mut guard_name = OsString::from(path);
        guard_name.push(".lock");
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(guard_name)
    }

    /// Forward to the running instance, or serve the first typed command locally.
    pub fn serve<C: std::fmt::Display>(
        name: &str,
        command: C,
        first: impl FnOnce(C, Self) -> Result<(), std::io::Error>,
    ) -> Result<(), std::io::Error> {
        let path = stilra_os_api::xdg::runtime_dir()
            .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?
            .join(name);
        if let Some(socket) = Self::claim(path, &command.to_string())? {
            first(command, socket)?;
        }

        Ok(())
    }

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

        let guard = Self::guard(path)?;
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

        let listener = stilra_os_api::private_socket::bind_stream(path)?;
        let mut socket = Self::new(listener)?;
        socket.path = Some(PathBuf::from(path));

        Ok(Some(socket))
    }
}

#[test]
fn invalid_command_word_exits_with_usage() {
    use std::{os::unix::ffi::OsStringExt, process::Command};
    const CHILD: &str = "STILRA_TEST_USAGE_CHILD";
    if let Some(word) = env::var_os(CHILD) {
        command_words([word], "example", "usage example");
        panic!("invalid word accepted");
    }

    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "instance::invalid_command_word_exits_with_usage",
            "--nocapture",
        ])
        .env(CHILD, OsString::from_vec(vec![0xff]))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage example"));
}
