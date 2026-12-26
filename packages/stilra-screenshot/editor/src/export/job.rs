//! The worker borrows immutable captures through Arc and owns the annotation history
//! until the reply, so retrying an export never copies a pristine frame.
use super::*;
use crate::{Look, annotations::Annotations, lifecycle::Gate};
use std::sync::Arc;
use stilra_wlclient::still::Still;

pub(crate) struct Job {
    still: Arc<Still>,
    crop: Rect,
    marks: Annotations,
    scratch: Vec<u32>,
    fonts: Option<(String, String)>,
    folder: Option<PathBuf>,
    gate: Gate,
    request: Request,
}

pub(crate) struct Reply {
    marks: Annotations,
    folder: Option<PathBuf>,
    result: io::Result<Option<JoinHandle<()>>>,
}

impl Editor {
    pub(super) fn start_export(&mut self, folder: Option<PathBuf>) -> super::super::Result<()> {
        let selection = self.selection.as_ref().ok_or("no selection")?;
        let crop = selection.crop.rect().ok_or("empty crop")?;
        let bounds = self.bounds(selection.output).ok_or("output disappeared")?;
        let output = self
            .displays
            .output(selection.output)
            .ok_or("output disappeared")?;
        let still = self.frames.get(output.name()).ok_or("no output pixels")?;
        let (area, still) = selection
            .window
            .as_ref()
            .map_or((bounds, still), |(area, frame)| (*area, frame));
        let crop = selection::pixel_rect(crop, area, still);
        if crop.is_empty() {
            return Err("empty crop".into());
        }
        let still = still.clone();
        let gate = self
            .lifecycle
            .begin_export()
            .ok_or("export already pending")?;
        let selection = self.selection.as_mut().expect("checked selection");
        let fonts = (!selection.marks.is_empty()).then(|| {
            let Look { font, mono, .. } = &self.look;
            (font.clone(), mono.clone())
        });
        let scratch = self
            .displays
            .get_mut(selection.output)
            .filter(|display| fonts.is_some() && display.pixels.capacity() >= still.pixels.len())
            .map(|display| std::mem::take(&mut display.pixels))
            .unwrap_or_default();
        let request = Request::new();
        request.mark("service:screenshot-queued", 0);
        let job = Job {
            still,
            crop,
            marks: std::mem::take(&mut selection.marks),
            scratch,
            fonts,
            folder,
            gate,
            request,
        };
        if let Err(error) = self.exports.submit(job) {
            let (mpsc::TrySendError::Disconnected(job) | mpsc::TrySendError::Full(job)) = error;
            selection.marks = job.marks;
            self.lifecycle.finish_export();
            return Err("screenshot export worker unavailable".into());
        }
        Ok(())
    }

    pub(crate) fn export_reply(&mut self, reply: Reply) {
        if !self.lifecycle.finish_export() {
            return;
        }
        match reply.result {
            Ok(clipboard) => {
                self.clipboard = clipboard;
                self.lifecycle.close();
            }
            Err(error) => {
                if let Some(selection) = &mut self.selection {
                    selection.marks = reply.marks;
                }
                let op = if reply.folder.is_some() {
                    "save"
                } else {
                    "copy"
                };
                self.action_failed(op, reply.folder.as_deref(), &error);
                self.change();
            }
        }
    }
}

impl Job {
    pub(crate) fn run(mut self) -> Reply {
        let result = self
            .request
            .measure("service:screenshot-encode", || self.encode())
            .and_then(|png| match &self.folder {
                Some(folder) => self
                    .request
                    .measure("service:screenshot-write", || {
                        write_if(&png, folder, || self.gate.publish())
                    })
                    .map(|_| None),
                None => copy(png, self.gate.clone()).map(Some),
            });
        Reply {
            marks: self.marks,
            folder: self.folder,
            result,
        }
    }

    fn encode(&mut self) -> io::Result<Vec<u8>> {
        let pixels = if let Some((font, mono)) = &self.fonts {
            self.scratch.clone_from(&self.still.pixels);
            let mut text = stilra_ui::Text::new(font, mono);
            self.marks
                .render(&mut self.scratch, extent(self.still.size), &mut text);
            &self.scratch
        } else {
            &self.still.pixels
        };
        png(pixels, self.still.size.width as usize, self.crop)
    }
}

#[test]
fn cancelled_staged_export_leaves_no_file() {
    let dir =
        stilra_os_files::file_tree::Stage::with_prefix(Path::new("/tmp"), ".export-").unwrap();
    let mut state = crate::lifecycle::Lifecycle::default();
    let gate = state.begin_export().unwrap();
    state.close();
    assert!(write_if(b"png", dir.path(), || gate.publish()).is_err());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
