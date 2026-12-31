//! Files binaries: the file manager, native selection and the stilra-files-portal FileChooser.
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

mod app;

use std::{env, io, path::PathBuf};

use stilra_desktop::file_picker::PickerRequest;

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: stilra_sys_profiling::heap_profile::SamplingAllocator =
    stilra_sys_profiling::heap_profile::SamplingAllocator;

fn main() {
    // The terminal invokes this exact mode directly. Never parse a directory
    // argument or a desktop activation request as a program to execute.
    let mut args = env::args_os().skip(1);
    if args
        .next()
        .is_some_and(|arg| arg == files_ops::fileops::terminal::COMMAND)
    {
        if let Err(error) = files_ops::fileops::terminal::run(args) {
            eprintln!("Files: {error}");
            std::process::exit(1);
        }
        return;
    }

    if !stilra_log::in_session() && env::args_os().skip(1).any(|arg| arg == "--dbus-activate") {
        std::process::exit(1);
    }

    stilra_sys::memory::tune_heap(2);

    let _logs = stilra_log::init("files");

    stilra_app::command("files", || stilra_app::profiling::on_exit("files", run));
}

fn run() -> std::io::Result<()> {
    if let Some(helper) = option_env!("STILRA_FILES_REMOVE_HELPER") {
        files_ops::fileops::set_remove_helper(helper);
    }

    let mut args = env::args_os().skip(1).peekable();

    if args
        .next_if(|argument| argument == "--file-chooser-portal")
        .is_some()
    {
        use std::{os::unix::process::CommandExt, process::Command};

        // Older activation files still pass this flag. A standalone build of
        // just the UI binary can still host the chooser itself.
        let executable = env::current_exe()?;
        let error = Command::new(executable.with_file_name("stilra-files-portal")).exec();
        if error.kind() == io::ErrorKind::NotFound {
            return stilra_desktop::file_picker::portal::serve(&executable);
        }
        return Err(error);
    }

    let mut config = stilra_config::default_path();

    if args
        .next_if(|argument| argument == PickerRequest::COMMAND)
        .is_some()
    {
        let config = config.unwrap_or_else(|| PathBuf::from("/etc/stilra/config"));
        return app::run_picker(config, PickerRequest::parse(args)?);
    }

    let mut path = None;
    let mut activate = false;

    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--config") => {
                config = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| io::Error::other("--config needs a path"))?,
                ));
            }
            Some("--dbus-activate") => activate = true,
            Some("--help" | "-h") => {
                println!("Usage: stilra-files [--config FILE] [DIRECTORY | --dbus-activate]");
                return Ok(());
            }
            _ if path.is_none() => path = Some(PathBuf::from(argument)),
            _ => return Err(io::Error::other("Expected one directory")),
        }
    }

    let directory = if activate {
        if path.is_some() {
            return Err(io::Error::other("--dbus-activate takes no directory"));
        }

        None
    } else {
        let path = path.unwrap_or_else(|| {
            env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
        });
        Some(env::current_dir()?.join(path))
    };

    let config = config.unwrap_or_else(|| PathBuf::from("/etc/stilra/config"));
    stilra_log::info!("startup", config = config, "file manager configuration");
    app::run(config, directory)?;

    Ok(())
}
