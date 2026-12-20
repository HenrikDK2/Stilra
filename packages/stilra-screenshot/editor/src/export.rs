use std::{
    error::Error,
    io,
    path::{Path, PathBuf},
    sync::mpsc,
    thread::{self, JoinHandle},
};

use stilra_dbus::{Connection, Message, Type, Value};
use stilra_image::Png;
use stilra_os::AtomicWrite;
use stilra_ui::Rect;
use stilra_wlclient::clipboard;

use super::{Command, Editor, extent, selection};
use stilra_app::profiling::Request;

impl Editor {
    fn png(&mut self) -> super::Result<Vec<u8>> {
        let selection = self.selection.as_ref().ok_or("no selection")?;
        let crop = selection
            .crop
            .rect()
            .filter(|crop| !crop.is_empty())
            .ok_or("empty crop")?;
        let bounds = self.bounds(selection.output).ok_or("output disappeared")?;
        let output = self
            .displays
            .outputs()
            .get(selection.output)
            .ok_or("output disappeared")?;
        let still = self.frames.get(output.name()).ok_or("no output pixels")?;
        let (area, still) = selection.source(bounds, still);
        let crop = selection::pixel_rect(crop, area, still);

        if crop.is_empty() {
            return Err("empty crop".into());
        }

        if selection.marks.is_empty() {
            return Ok(png(&still.pixels, still.size.width as usize, crop)?);
        }

        // The last presentation is in previous. The next draw overwrites
        // pixels completely, including after a failed export.
        let mut fallback = Vec::new();
        let pixels = self
            .displays
            .get_mut(selection.output)
            .map(|display| &mut display.pixels)
            .filter(|pixels| pixels.capacity() >= still.pixels.len())
            .unwrap_or(&mut fallback);
        pixels.clone_from(&still.pixels);
        selection
            .marks
            .render(pixels, extent(still.size), &mut self.text);

        Ok(png(pixels, still.size.width as usize, crop)?)
    }

    pub(super) fn apply_pending(&mut self) {
        let Some(command) = self.lifecycle.take_command() else {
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
                self.lifecycle.close();
                Ok(())
            }),
            Command::Save(folder) => {
                let request = Request::new();
                request.mark("service:screenshot-queued", 0);
                request
                    .measure("service:screenshot-encode", || self.png())
                    .and_then(|png| {
                        request.measure("service:screenshot-write", || write(&png, &folder))?;
                        self.lifecycle.close();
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
    let path = AtomicWrite::private(folder.join(format!("{stem}.png"))).write_numbered(bytes)?;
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
