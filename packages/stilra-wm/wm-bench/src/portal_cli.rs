//! `wm-bench portal`: the D-Bus side of the portal benchmarks, for drivers in stilra-dev
//! (which links no workspace crate). Each command takes the sandbox bus address explicitly.
//!
//! - `wait-owner ADDRESS NAME...`: returns once every name has an owner.
//! - `cast ADDRESS -- PROGRAM ARGS...`: opens a ScreenCast session through the frontend,
//!   prints `stream node=N serial=S size=WxH source_type=T` per stream, then runs PROGRAM with
//!   the session's PipeWire fd inherited (`{fd}` and `{serial}` in ARGS are replaced), prints
//!   `spawned pid=P`, waits for it, closes the session and exits with its status.

use std::{
    io::{self, Write},
    process::Command,
};

use crate::portal::{Bus, Cast};

const USAGE: &str = "usage: wm-bench portal wait-owner ADDRESS NAME... | \
    cast ADDRESS -- PROGRAM [ARGS]";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn main(args: &[String]) -> Result<i32> {
    match args {
        [command, address, names @ ..] if command == "wait-owner" && !names.is_empty() => {
            let mut bus = Bus::connect(address)?;

            for name in names {
                bus.wait_owner(name)?;
            }

            Ok(0)
        }
        [command, address, separator, program, rest @ ..]
            if command == "cast" && separator == "--" =>
        {
            cast(address, program, rest)
        }

        _ => Err(USAGE.into()),
    }
}

fn cast(address: &str, program: &str, args: &[String]) -> Result<i32> {
    let mut bus = Bus::connect(address)?;
    let session = Cast::create(&mut bus)?;
    let streams = session.start(&mut bus)?;
    let mut out = io::stdout().lock();

    for stream in &streams {
        let (width, height) = stream.size().unwrap_or_default();
        let kind = stream.source_type().unwrap_or_default();
        writeln!(
            out,
            "stream node={} serial={} size={width}x{height} source_type={kind}",
            stream.node,
            stream.serial(),
        )?;
    }

    let serial = streams.first().map(|stream| stream.serial()).unwrap_or(0);
    let fd = session.remote(&mut bus)?;
    let mut command = Command::new(program);
    let number = stilra_sys::inherit::descriptor(&mut command, &fd)?;
    command.args(args.iter().map(|arg| {
        arg.replace("{fd}", &number.to_string())
            .replace("{serial}", &serial.to_string())
    }));
    out.flush()?;
    let mut child = command.spawn()?;
    drop(fd);
    writeln!(out, "spawned pid={}", child.id())?;
    out.flush()?;
    drop(out);
    let status = child.wait()?;
    session.close(&mut bus)?;

    // A signal death (the driver stops consumers with SIGTERM) maps to 128 + signal.
    let code = status.code().unwrap_or_else(|| {
        use std::os::unix::process::ExitStatusExt;

        128 + status.signal().unwrap_or(0)
    });

    Ok(code)
}
