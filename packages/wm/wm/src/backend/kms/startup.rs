use std::{
    io,
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

/// Dropping the sender after the first page flip disarms the absolute deadline.
pub fn deadline(scale: u32) -> io::Result<Sender<()>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("first-present".into())
        .spawn(move || {
            if receiver.recv_timeout(Duration::from_secs(10) / scale)
                == Err(RecvTimeoutError::Timeout)
            {
                stilra_log::fatal(
                    "Stilra startup watchdog: no output presented within startup deadline",
                );
                std::process::exit(1);
            }
        })?;

    Ok(sender)
}
