//! Backlight key policy. The shared device handles level conversion.
use crate::{command::Command, reading::Reading};
use std::{
    io,
    sync::{Arc, Mutex, mpsc},
    thread,
};
use stilra_backlight::{Backlight, SYSFS};
use stilra_login::RequestKind;

#[derive(Default)]
pub struct Brightness(Option<(Backlight, Writer)>);

impl Brightness {
    pub fn change(&mut self, command: &Command) -> Option<Reading> {
        if self.0.is_none() {
            self.0 = find().and_then(|device| {
                let name = device.name().to_owned();
                let writer =
                    Writer::new(move |raw| RequestKind::Brightness { device: &name, raw }.run());
                match writer {
                    Ok(writer) => Some((device, writer)),
                    Err(error) => {
                        stilra_log::warn!("app", "osd: brightness worker: {error}");
                        None
                    }
                }
            });
        }

        let Some((backlight, writer)) = &mut self.0 else {
            stilra_log::warn!("app", "osd: no backlight device");
            return None;
        };

        let idle = {
            let state = writer.pending.lock().unwrap();
            state.failed || (!state.writing && state.level.is_none())
        };
        if idle {
            if let Err(error) = backlight.refresh() {
                stilra_log::warn!("app", "osd: reading brightness: {error}");
                return None;
            }
            writer.pending.lock().unwrap().failed = false;
        }
        match apply(backlight, writer, command) {
            Ok(reading) => Some(reading),
            Err(error) => {
                stilra_log::warn!("app", "osd: submitting brightness: {error}");
                self.0 = None;
                None
            }
        }
    }
}

fn find() -> Option<Backlight> {
    let root = stilra_sys::test_string!("OSD_BACKLIGHT_ROOT").unwrap_or_else(|| SYSFS.into());
    Backlight::builder().requested_level().discover(root)
}

fn apply(backlight: &mut Backlight, writer: &Writer, command: &Command) -> io::Result<Reading> {
    const STEP: i16 = 5;
    const MINIMUM_RAW: u32 = 1;

    let delta = if *command == Command::BrightnessUp {
        STEP
    } else {
        -STEP
    };
    let raw = backlight.step(delta, MINIMUM_RAW);
    writer.submit(raw)?;
    Ok(Reading::Brightness {
        percent: u16::from(backlight.percent()),
    })
}

#[derive(Default)]
struct Pending {
    level: Option<u32>,
    failed: bool,
    writing: bool,
}

struct Writer {
    pending: Arc<Mutex<Pending>>,
    wake: Option<mpsc::SyncSender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Writer {
    fn new(write: impl Fn(u32) -> io::Result<()> + Send + 'static) -> io::Result<Self> {
        let pending = Arc::new(Mutex::new(Pending::default()));
        let requests = pending.clone();
        let (wake, ready) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("brightness".into())
            .spawn(move || {
                while ready.recv().is_ok() {
                    let level = {
                        let mut state = requests.lock().unwrap();
                        state.writing = state.level.is_some();
                        state.level.take()
                    };
                    if let Some(level) = level {
                        let result = write(level);
                        let mut state = requests.lock().unwrap();
                        state.writing = false;
                        state.failed = result.is_err() && state.level.is_none();
                        drop(state);
                        if let Err(error) = result {
                            stilra_log::warn!("app", "osd: SetBrightness failed: {error}");
                        }
                    }
                }
            })?;
        Ok(Self {
            pending,
            wake: Some(wake),
            worker: Some(worker),
        })
    }

    fn submit(&self, raw: u32) -> io::Result<()> {
        self.pending.lock().unwrap().level = Some(raw);
        match self.wake.as_ref().expect("taken only by drop").try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Shutdown follows the last queued target, even if the popup closed while logind was busy.
        drop(self.wake.take());
        if self.worker.take().expect("taken only here").join().is_err() {
            stilra_log::warn!("app", "osd: brightness worker panicked");
        }
    }
}

#[cfg(test)]
mod tests;
