use crate::{state::State, trace::Event};
use std::{collections::BTreeSet, io, os::fd::AsFd, time::Instant};
use stilra_sys::event::{Poll, Timer};

pub const TOKEN: u64 = 11;
type Start = (String, Vec<String>);

pub struct Autostart {
    scale: u32,
    timer: Timer,
    attempted: BTreeSet<Start>,
    pending: Vec<(Instant, Start)>,
}

impl Autostart {
    pub fn new(poll: &Poll, scale: u32) -> io::Result<Self> {
        let timer = Timer::new()?;
        poll.watch(timer.as_fd(), TOKEN)?;

        Ok(Self {
            scale,
            timer,
            attempted: Default::default(),
            pending: Vec::new(),
        })
    }

    pub fn configure(&mut self, state: &State) -> io::Result<()> {
        if state.greeter {
            return Ok(());
        }

        let armed = self.pending.first().map(|(time, _)| *time);
        let now = Instant::now();
        let mut pending = Vec::new();

        for app in &state.apps {
            let Some(words) = &app.start else { continue };
            let key = (app.pattern.clone(), words.clone());

            if !self.attempted.contains(&key) {
                let deadline = self
                    .pending
                    .iter()
                    .find(|(_, old)| *old == key)
                    .map_or(now + app.delay / self.scale, |(time, _)| *time);
                pending.push((deadline, key));
            }
        }

        pending.sort_by_key(|(time, _)| *time);
        self.pending = pending;

        self.arm(armed)
    }

    pub fn fired(&mut self, state: &mut State, socket: &str) -> io::Result<()> {
        self.timer.consume()?;
        let now = Instant::now();
        let due = self.pending.partition_point(|(time, _)| *time <= now);

        for (_, key) in self.pending.drain(..due) {
            state.pass_activation_token();

            match state.programs.start(&key.1, socket) {
                Ok(pid) => {
                    state.trace.push(Event::Number("autostart", pid.into()));
                    state.share_scope_request(pid, &key.0);
                }
                Err(e) => {
                    let message = if e.kind() == io::ErrorKind::NotFound {
                        format!("'{}' was not found", key.1[0])
                    } else {
                        format!("Could not start '{}': {e}", key.1[0])
                    };
                    state.show_notice(&message);
                }
            }

            self.attempted.insert(key);
        }

        self.arm(None)
    }

    fn arm(&self, armed: Option<Instant>) -> io::Result<()> {
        let next = self.pending.first().map(|(time, _)| *time);

        if next == armed {
            return Ok(());
        }

        self.timer.set(next.map_or(0, |time| {
            time.saturating_duration_since(Instant::now())
                .as_nanos()
                .max(1) as u64
        }))
    }
}
