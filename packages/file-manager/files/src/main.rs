mod app;

use std::{env, io, path::PathBuf};

use stilra_desktop::file_picker::PickerRequest;

/// Off, this is the system allocator plus one relaxed load; profiling turns sampling on.
#[global_allocator]
static ALLOCATOR: stilra_sys_profiling::heap_profile::SamplingAllocator =
    stilra_sys_profiling::heap_profile::SamplingAllocator;

fn main() {
    if !stilra_log::in_session() && env::args_os().skip(1).any(|arg| arg == "--dbus-activate") {
        std::process::exit(1);
    }

    let _logs = stilra_log::init("files");

    stilra_app::command("files", || stilra_app::profiling::on_exit("files", run));
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1).peekable();

    if args
        .next_if(|argument| argument == "--file-chooser-portal")
        .is_some()
    {
        return Ok(stilra_desktop::file_picker::portal::serve()?);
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
                println!("Usage: files [--config FILE] [DIRECTORY | --dbus-activate]");
                return Ok(());
            }
            _ if path.is_none() => path = Some(PathBuf::from(argument)),
            _ => return Err(io::Error::other("Expected one directory").into()),
        }
    }

    let directory = if activate {
        if path.is_some() {
            return Err(io::Error::other("--dbus-activate takes no directory").into());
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
