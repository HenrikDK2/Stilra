//! Wayland event loop, worker lanes, subscriptions and command-line startup.
#![forbid(unsafe_code)]

mod command_socket;
#[cfg(feature = "clock")]
mod minute_clock;
#[cfg(feature = "clock")]
pub use minute_clock::{ClockReading, MinuteClock};
mod lane;
pub mod priority_lanes;
mod watch_file;
pub use lane::{Completions, Lane, WorkerPool};
#[cfg(feature = "config")]
mod config;
pub use command_socket::CommandSocket;
#[cfg(feature = "audio")]
mod audio;
#[cfg(feature = "audio")]
pub use stilra_pulse as pulse;
mod instance;
pub use instance::{cli, command_cli, log};
mod lock_loop;
#[cfg(feature = "lock-watch")]
pub mod lock_watch;
#[cfg(feature = "config")]
pub use config::Config;
mod mailbox;
pub use mailbox::Mailbox;
pub mod profiling;
mod runtime;
mod subscription;
#[cfg(feature = "dbus")]
pub mod system_bus;
pub use subscription::{EventService, Interest, ServiceHandle};

pub use runtime::{Runtime, Timeout, worker};

pub use stilra_wlclient_transport as wl;

/// Report a command failure with the program name and exit with status one.
pub fn command(name: &str, run: impl FnOnce() -> Result<(), std::io::Error>) {
    profiling::phase("startup:main");
    profiling::start_heap_sampler();

    if let Err(error) = run() {
        stilra_log::fatal(format_args!("{name}: {error}"));
        std::process::exit(1);
    }
}

/// Run a command that determines its own process exit status.
pub fn command_status(name: &str, run: impl FnOnce() -> Result<i32, std::io::Error>) -> ! {
    profiling::phase("startup:main");
    profiling::start_heap_sampler();

    match run() {
        Ok(status) => {
            stilra_log::flush();
            std::process::exit(status)
        }
        Err(error) => {
            stilra_log::fatal(format_args!("{name}: {error}"));
            std::process::exit(1);
        }
    }
}

/// Read a parsed command or print the supplied usage and exit with status two.
pub fn usage_or_exit<T>(name: &str, usage: &str, options: Result<T, impl std::fmt::Display>) -> T {
    options.unwrap_or_else(|error| {
        log(name, format_args!("{error}\n{usage}"));
        stilra_log::flush();
        std::process::exit(2)
    })
}
