mod app;

use std::{env, io, path::PathBuf};

fn main() {
    stilra_app::command("files", run);
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let mut config = stilra_config::default_path();
    let mut path = None;

    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--config") => {
                config = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| io::Error::other("--config needs a path"))?,
                ));
            }
            Some("--help" | "-h") => {
                println!("Usage: files [--config FILE] [DIRECTORY]");
                return Ok(());
            }
            _ if path.is_none() => path = Some(PathBuf::from(argument)),
            _ => return Err(io::Error::other("Expected one directory").into()),
        }
    }

    let home = env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    let directory = env::current_dir()?.join(path.unwrap_or(home));
    let config = config.unwrap_or_else(|| PathBuf::from("/etc/stilra/config"));
    app::run(config, directory)?;

    Ok(())
}
