//! Client of the compositor's test-only `stilra_test_control_v1` global.
//!
//! A dispatch thread reads the connection and forwards events over a channel, so every wait has
//! a deadline without polling or sleeping.

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::{Connection, Dispatch, QueueHandle};

pub use stilra_protocols::client::test_control as protocol;

use protocol::stilra_test_control_v1::{Event as Wire, StilraTestControlV1};

/// One mapped toplevel, logical pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub id: u32,
    pub app_id: String,
    pub title: String,
    pub rect: [i32; 4],
    pub focused: bool,
}

mod frame;
pub use frame::Frame;

fn remaining(end: Instant) -> io::Result<Duration> {
    end.checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

#[derive(Debug)]
enum Event {
    Authenticated,
    Window(Window),
    WindowsDone,
    Changed,
    Frame {
        fd: OwnedFd,
        width: u32,
        height: u32,
        stride: u32,
    },
    Idle(bool),
    Unsupported(String, String),
    Closed(String),
}

struct Forward(Sender<Event>);

impl Dispatch<WlRegistry, GlobalListContents> for Forward {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<StilraTestControlV1, ()> for Forward {
    fn event(
        forward: &mut Self,
        _: &StilraTestControlV1,
        event: Wire,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let event = match event {
            Wire::Authenticated => Event::Authenticated,
            Wire::Window {
                id,
                app_id,
                title,
                x,
                y,
                width,
                height,
                focused,
            } => Event::Window(Window {
                id,
                app_id,
                title,
                rect: [x, y, width, height],
                focused: focused != 0,
            }),
            Wire::WindowsDone { .. } => Event::WindowsDone,
            Wire::WindowsChanged { .. } => Event::Changed,
            Wire::Frame {
                fd,
                width,
                height,
                stride,
                ..
            } => Event::Frame {
                fd,
                width,
                height,
                stride,
            },
            Wire::Idle { settled } | Wire::ClockAdvanced { settled } => Event::Idle(settled != 0),
            Wire::Unsupported { request, reason } => Event::Unsupported(request, reason),
            // Generated events are non-exhaustive across crates; the compositor sends none else.
            _ => return,
        };

        let _ = forward.0.send(event);
    }
}

pub struct Control {
    connection: Connection,
    object: StilraTestControlV1,
    events: Receiver<Event>,
    backlog: VecDeque<Event>,
}

fn closed(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, reason.into())
}

impl Control {
    /// Connect to the compositor socket at `socket`, bind the global and present `secret`.
    pub fn connect(socket: &Path, secret: &str, timeout: Duration) -> io::Result<Self> {
        let stream = UnixStream::connect(socket)?;
        let connection =
            Connection::from_socket(stream).map_err(|error| closed(error.to_string()))?;
        let (globals, mut queue) = registry_queue_init::<Forward>(&connection)
            .map_err(|error| closed(error.to_string()))?;
        let object: StilraTestControlV1 =
            globals.bind(&queue.handle(), 1..=1, ()).map_err(|_| {
                closed("no stilra_test_control_v1: compositor built without `testing`?")
            })?;
        let (sender, events) = mpsc::channel();
        let mut forward = Forward(sender.clone());
        object.authenticate(secret.to_owned());
        connection
            .flush()
            .map_err(|error| closed(error.to_string()))?;
        thread::spawn(move || {
            loop {
                if let Err(error) = queue.blocking_dispatch(&mut forward) {
                    let _ = sender.send(Event::Closed(error.to_string()));
                    break;
                }
            }
        });

        let mut control = Self {
            connection,
            object,
            events,
            backlog: VecDeque::new(),
        };

        control.wait(timeout, |event| matches!(event, Event::Authenticated))?;

        Ok(control)
    }

    fn flush(&self) -> io::Result<()> {
        self.connection
            .flush()
            .map_err(|error| closed(error.to_string()))
    }

    fn wait(
        &mut self,
        timeout: Duration,
        mut wanted: impl FnMut(&Event) -> bool,
    ) -> io::Result<Event> {
        if let Some(index) = self.backlog.iter().position(&mut wanted) {
            return Ok(self.backlog.remove(index).expect("index from position"));
        }

        let deadline = Instant::now() + timeout;

        loop {
            match self.events.recv_timeout(remaining(deadline)?) {
                Ok(Event::Closed(reason)) => return Err(closed(reason)),
                Ok(event) if wanted(&event) => return Ok(event),
                Ok(Event::Unsupported(request, reason)) => {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        format!("{request}: {reason}"),
                    ));
                }
                Ok(event) => self.backlog.push_back(event),
                Err(RecvTimeoutError::Timeout) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "control event timed out",
                    ));
                }
                Err(RecvTimeoutError::Disconnected) => return Err(closed("control thread ended")),
            }
        }
    }

    /// The current window list.
    pub fn windows(&mut self) -> io::Result<Vec<Window>> {
        self.windows_before(Instant::now() + Duration::from_secs(5))
    }
    fn windows_before(&mut self, end: Instant) -> io::Result<Vec<Window>> {
        remaining(end)?;
        self.backlog
            .retain(|event| !matches!(event, Event::Window(_) | Event::WindowsDone));
        self.object.list_windows();
        self.flush()?;
        let mut windows = Vec::new();

        loop {
            match self.wait(remaining(end)?, |event| {
                matches!(event, Event::Window(_) | Event::WindowsDone)
            })? {
                Event::Window(window) => windows.push(window),
                _ => return Ok(windows),
            }
        }
    }

    /// The window list once `ready` accepts it; waits on change events, never polls.
    pub fn wait_windows(
        &mut self,
        timeout: Duration,
        mut ready: impl FnMut(&[Window]) -> bool,
    ) -> io::Result<Vec<Window>> {
        let deadline = Instant::now() + timeout;

        loop {
            // Drop stale change notes: the list below is newer than all of them.
            self.backlog
                .retain(|event| !matches!(event, Event::Changed));
            let windows = self.windows_before(deadline)?;

            if ready(&windows) {
                return Ok(windows);
            }

            let left = remaining(deadline)?;
            self.wait(left, |event| matches!(event, Event::Changed))
                .map_err(|error| {
                    io::Error::new(error.kind(), format!("{error}; last windows: {windows:?}"))
                })?;
        }
    }

    pub fn focus(&mut self, id: u32) -> io::Result<()> {
        self.object.focus(id);
        self.flush()
    }

    pub fn pointer_motion(&mut self, x: f64, y: f64) -> io::Result<()> {
        self.object.pointer_motion(x, y);
        self.flush()
    }

    pub fn pointer_button(&mut self, button: u32, pressed: bool) -> io::Result<()> {
        self.object.pointer_button(button, pressed.into());
        self.flush()
    }

    pub fn key(&mut self, keycode: u32, pressed: bool) -> io::Result<()> {
        self.object.key(keycode, pressed.into());
        self.flush()
    }

    /// The last composited frame.
    pub fn frame(&mut self) -> io::Result<Frame> {
        self.object.capture_frame();
        self.flush()?;

        let Event::Frame {
            fd,
            width,
            height,
            stride,
        } = self.wait(Duration::from_secs(10), |event| {
            matches!(event, Event::Frame { .. })
        })?
        else {
            unreachable!("filtered above")
        };
        // The compositor wrote through its own offset; read from the start.
        let file = File::from(fd);
        let length = (stride as usize)
            .checked_mul(height as usize)
            .ok_or(io::ErrorKind::InvalidData)?;
        if width.checked_mul(4).is_none_or(|row| row > stride)
            || length as u64 > file.metadata()?.len()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }

        let mut pixels = vec![0; length];
        file.read_exact_at(&mut pixels, 0)?;

        Ok(Frame {
            width,
            height,
            stride,
            pixels,
        })
    }

    /// Whether the compositor has nothing animating, drawing or pending.
    pub fn idle(&mut self) -> io::Result<bool> {
        self.object.query_idle();
        self.flush()?;

        match self.wait(Duration::from_secs(5), |event| {
            matches!(event, Event::Idle(_))
        })? {
            Event::Idle(settled) => Ok(settled),
            _ => unreachable!("filtered above"),
        }
    }

    /// Advance the virtual clock by `ns`; answers with idle state once applied.
    pub fn advance_clock(&mut self, ns: u64) -> io::Result<bool> {
        self.object.advance_clock((ns >> 32) as u32, ns as u32);
        self.flush()?;

        match self.wait(Duration::from_secs(5), |event| {
            matches!(event, Event::Idle(_))
        })? {
            Event::Idle(settled) => Ok(settled),
            _ => unreachable!("filtered above"),
        }
    }
}

#[cfg(test)]
mod tests;
