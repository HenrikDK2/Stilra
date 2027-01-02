//! Private udev and evdev fixtures for the fake KMS clock.

use crate::hotplug::{Node, watch_nodes};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::{
        fd::AsFd,
        unix::fs::{FileTypeExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};
use wm_input::devices::Spec;
use wm_input_ops::input_devices::apply::DeviceApplyState as _;
use wm_input_ops::input_devices::lifecycle::DeviceLifecycleState as _;
use wm_state::State;
use wm_trace_model::Event;

use stilra_sys::{event::Poll, inotify::DirectoryWatch};

pub const NODES: u64 = (1 << 55) + 1;
pub const POINTER: u64 = crate::hotplug::INPUT_TOKEN_BASE;
const O_NONBLOCK: i32 = 0o4000;
const RECORD_BYTES: usize = 24;

struct Pointer {
    file: File,
    node: Node,
    id: usize,
}

pub struct Controls {
    pub directory: PathBuf,
    pub watch: DirectoryWatch,
    pointer: Option<Pointer>,
}

impl Controls {
    #[cfg(feature = "unit-tests")]
    pub fn with_pointer(file: File, node: Node, id: usize) -> Self {
        Self {
            directory: PathBuf::new(),
            watch: DirectoryWatch::new(&[]).expect("empty watch"),
            pointer: Some(Pointer { file, node, id }),
        }
    }

    pub fn hold_flip(&self) -> bool {
        self.directory.join("hold-flip").exists()
    }

    pub fn new(directory: PathBuf, poll: &Poll) -> io::Result<Self> {
        let watch = watch_nodes(poll, &directory, NODES)?;

        Ok(Self {
            directory,
            watch,
            pointer: None,
        })
    }

    pub fn reconcile(&mut self, poll: &Poll, state: &mut State) -> io::Result<()> {
        let path = self.directory.join("event0");

        if self
            .pointer
            .as_ref()
            .is_some_and(|pointer| pointer.node.replaced(&path))
        {
            self.remove(state);
        }

        if self.pointer.is_some() {
            return Ok(());
        }

        let Some((file, node)) = open_fifo(&path)? else {
            return Ok(());
        };

        poll.watch(file.as_fd(), POINTER)?;
        let id = state.add_input_device("fake KMS pointer", Spec::Mouse);
        self.pointer = Some(Pointer { file, node, id });
        state.trace.push(Event::Number("kms-input-add", 0));
        eprintln!("fake KMS input added");

        Ok(())
    }

    pub fn remove(&mut self, state: &mut State) {
        let Some(pointer) = self.pointer.take() else {
            return;
        };

        state.remove_input_device(pointer.id);

        state.trace.push(Event::Number("kms-input-remove", 0));
        eprintln!("fake KMS input removed");
    }

    pub fn ready(&mut self, state: &mut State) -> io::Result<()> {
        let Some(pointer) = &mut self.pointer else {
            return Ok(());
        };

        let mut bytes = [0; 32 * RECORD_BYTES];
        let mut records = [stilra_input::Raw::default(); 32];

        loop {
            let count = match pointer.file.read(&mut bytes) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) => return Err(error),
                Ok(0) => return Ok(()),
                Ok(count) => count / RECORD_BYTES,
            };

            for (record, chunk) in records[..count]
                .iter_mut()
                .zip(bytes.as_chunks::<RECORD_BYTES>().0)
            {
                *record = wm_input::source::decode(chunk);
            }

            state.device_records(pointer.id, &records[..count]);
        }
    }
}

fn open_fifo(path: &Path) -> io::Result<Option<(File, Node)>> {
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let metadata = file.metadata()?;

    Ok(metadata
        .file_type()
        .is_fifo()
        .then(|| (file, metadata.into())))
}
