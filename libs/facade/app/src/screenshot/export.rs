use std::{
    error::Error,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    thread::{self, JoinHandle},
};

use stilra_dbus::{Connection, Message, Type, Value};
use stilra_image::Png;
use stilra_os::AtomicWrite;
use stilra_ui::Rect;
use stilra_wlclient::clipboard;

use super::{Command, Editor};
use crate::profiling::Request;

impl Editor {
    pub(super) fn apply_pending(&mut self) {
        let Some(command) = self.pending.take() else {
            return;
        };

        let (operation, path) = match &command {
            Command::Copy => ("copy", None),
            Command::Save(folder) => ("save", Some(folder.clone())),
            Command::ChooseDestination(_) => ("open-folder", Some(self.folder.clone())),
        };

        let result = match command {
            Command::Copy => self.png().and_then(|png| {
                self.clipboard = Some(copy(png)?);
                self.closed = true;
                Ok(())
            }),
            Command::Save(folder) => {
                let request = Request::new();
                request.mark("service:screenshot-queued", 0);
                request
                    .measure("service:screenshot-encode", || self.png())
                    .and_then(|png| {
                        request.measure("service:screenshot-write", || write(&png, &folder))?;
                        self.closed = true;
                        Ok(())
                    })
            }
            Command::ChooseDestination(action) => self.open_destination(action).map_err(Into::into),
        };

        if let Err(error) = result {
            self.action_failed(operation, path.as_deref(), error.as_ref());
        }

        self.change();
    }

    pub(super) fn action_failed(
        &mut self,
        operation: &str,
        path: Option<&Path>,
        error: &(dyn Error + 'static),
    ) {
        let errno = error
            .downcast_ref::<io::Error>()
            .and_then(io::Error::raw_os_error);
        stilra_log::warn!(
            "action",
            operation = operation,
            path = path,
            errno = errno,
            "screenshot action failed: {error}"
        );
        self.notice = Some(error.to_string());
    }
}

pub(super) fn png(pixels: &[u32], stride: usize, crop: Rect) -> io::Result<Vec<u8>> {
    let width = crop.width as usize;
    let height = crop.height as usize;
    let start = crop.y as usize * stride + crop.x as usize;

    Png::default()
        .write_rows(&pixels[start..], width, height, stride)
        .map_err(io::Error::other)
}

pub(super) fn write(bytes: &[u8], folder: &Path) -> io::Result<PathBuf> {
    let stem = format!(
        "Screenshot from {}",
        stilra_time::LocalTime::now().file_stamp()
    );
    let base = folder.join(format!("{stem}.png"));
    let mut saved = None;
    AtomicWrite::private(&base).publish(
        |file| file.write_all(bytes),
        |temporary, base| {
            for number in 1.. {
                let path = if number == 1 {
                    base.to_owned()
                } else {
                    folder.join(format!("{stem} ({number}).png"))
                };

                match stilra_sys::rename::exclusive(temporary, &path) {
                    Ok(()) => {
                        saved = Some(path);
                        return Ok(());
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error),
                }
            }

            unreachable!()
        },
    )?;
    let path = saved.expect("published screenshot");
    notify("Screenshot saved", &path.to_string_lossy());

    Ok(path)
}

pub(super) fn copy(bytes: Vec<u8>) -> io::Result<JoinHandle<()>> {
    let (result, ready) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("screenshot-clipboard".into())
        .spawn(move || {
            let offered = clipboard::offer_owned("image/png", bytes, || {
                let _ = result.send(Ok(()));
                notify("Screenshot copied", "PNG image copied to the clipboard");
            });

            if let Err(error) = offered {
                let _ = result.try_send(Err(io::Error::other(error.to_string())));
            }
        })?;
    ready.recv().map_err(io::Error::other)??;

    Ok(worker)
}

fn notify(title: &str, body: &str) {
    let Ok(mut bus) = Connection::session() else {
        return;
    };

    let _ = bus.send(Message::call(
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        vec![
            Value::String("Screenshot".into()),
            Value::U32(0),
            Value::String("camera-photo".into()),
            Value::String(title.into()),
            Value::String(body.into()),
            Value::Array(Type::Basic('s'), Vec::new()),
            Value::dict_sv([]),
            Value::I32(-1),
        ],
    ));
    let _ = bus.flush();
}
