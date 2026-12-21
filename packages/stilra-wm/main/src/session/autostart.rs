use crate::{state::State, trace::Event};
use std::{collections::BTreeSet, io, time::Instant};
use stilra_sys::event::{Poll, Timer};

pub const TOKEN: u64 = 11;
type Start = (String, Vec<String>);

struct Pending {
    deadline: Instant,
    key: Start,
    silent: bool,
}

pub struct Autostart {
    scale: u32,
    timer: Timer,
    attempted: BTreeSet<Start>,
    pending: Vec<Pending>,
}

impl Autostart {
    pub fn new(poll: &Poll, scale: u32) -> io::Result<Self> {
        let timer = Timer::registered(poll, TOKEN)?;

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

        let armed = self.pending.first().map(|start| start.deadline);
        let now = Instant::now();
        let mut pending = Vec::new();

        for app in &state.apps {
            let Some(words) = &app.start else { continue };
            let key = (app.pattern.clone(), words.clone());

            if !self.attempted.contains(&key) {
                // perf-ok: small bounded `pending`; linear scan beats building an index
                let deadline = self
                    // perf-ok: small bounded `pending`; linear scan beats building an index
                    .pending
                    .iter()
                    .find(|start| start.key == key)
                    .map_or(now + app.delay / self.scale, |start| start.deadline);
                pending.push(Pending {
                    deadline,
                    key,
                    silent: app.silent,
                });
            }
        }

        // perf-ok: stable sort keeps configured order among starts with the same deadline.
        pending.sort_by_key(|start| start.deadline);
        self.pending = pending;

        self.arm(armed)
    }

    pub fn fired(&mut self, state: &mut State, socket: &str) -> io::Result<()> {
        if !self.timer.expired()? {
            return Ok(());
        }

        let now = Instant::now();
        let due = self.pending.partition_point(|start| start.deadline <= now);

        for Pending { key, silent, .. } in self.pending.drain(..due) {
            if !silent {
                state.pass_activation_token();
            }

            match state.programs.start(&key.1, socket, Some(&key.0)) {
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
        let next = self.pending.first().map(|start| start.deadline);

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
