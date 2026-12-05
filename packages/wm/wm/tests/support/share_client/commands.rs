//! Command interpreter: one request sequence and one reply line per command.
use std::{collections::HashMap, path::PathBuf};

use wayland_client::EventQueue;

use super::protocol::{
    wm_share_consent_v1::Answer, wm_share_picker_v1::WmSharePickerV1, wm_share_session_v1,
    wm_share_source_v1::WmShareSourceV1, wm_share_v1::WmShareV1,
};

use super::{Offer, Outcome, PickerView, Portal, Stream};

mod frames;

/// Owns the connection objects the commands refer to by flow name.
pub(super) struct Driver {
    queue: EventQueue<Portal>,
    state: Portal,
    share: WmShareV1,
    sources: HashMap<String, WmShareSourceV1>,
    picker: Option<WmSharePickerV1>,
    /// Where `wait` writes `<session>.rgb`.
    directory: PathBuf,
}

/// Parse a decimal word into a protocol enum.
fn enum_arg<T: TryFrom<u32>>(word: &str) -> Outcome<T> {
    T::try_from(word.parse()?).map_err(|_| format!("bad enum value {word}").into())
}

impl Driver {
    pub(super) fn new(
        queue: EventQueue<Portal>,
        state: Portal,
        share: WmShareV1,
        directory: PathBuf,
    ) -> Self {
        Self {
            queue,
            state,
            share,
            sources: HashMap::new(),
            picker: None,
            directory,
        }
    }

    pub(super) fn execute(&mut self, command: &str) -> Outcome<String> {
        let words: Vec<&str> = command.split_whitespace().collect();

        match words.as_slice() {
            ["ready"] => {
                self.share.ready();
                self.acknowledge()
            }
            ["source", name, kind, arguments @ ..] => self.source(name, kind, arguments),
            ["session", arguments @ ..] => self.session(arguments),
            ["pool", arguments @ ..] => self.pool(arguments),
            ["arm", name, slot] => self.arm(name, slot.parse()?),
            ["wait", name] => self.wait(name),
            ["poll"] => self.poll(),
            ["retarget", name, source] => {
                let source = self.source_named(source)?.clone();
                self.stream(name)?.session.retarget(&source);
                self.acknowledge()
            }
            ["pause", name, on] => {
                self.stream(name)?.session.pause(on.parse()?);
                self.acknowledge()
            }
            ["refresh", name] => {
                self.stream(name)?.session.refresh();
                self.acknowledge()
            }
            ["private", on] => {
                self.share.set_private(on.parse()?);
                self.acknowledge()
            }
            ["stop", name] => {
                self.stream(name)?
                    .session
                    .stop(wm_share_session_v1::Reason::Client);
                self.acknowledge()
            }
            ["viewer", name, id, viewer] => {
                self.stream(name)?
                    .session
                    .viewer_added(id.parse()?, (*viewer).to_owned());
                self.acknowledge()
            }
            ["unviewer", name, id] => {
                self.stream(name)?.session.viewer_removed(id.parse()?);
                self.acknowledge()
            }
            ["grant", id, app_key, label, mode] => {
                let (id, app_key, label) = ((*id).to_owned(), (*app_key).to_owned(), *label);
                self.share
                    .grant(id, app_key, label.to_owned(), mode.parse()?);
                self.acknowledge()
            }
            ["ungrant", id] => {
                self.share.grant_removed((*id).to_owned());
                self.acknowledge()
            }
            ["shortcut", session, id, trigger] => {
                let (session, id) = ((*session).to_owned(), (*id).to_owned());
                self.share.bind_shortcut(session, id, (*trigger).to_owned());
                self.acknowledge()
            }
            ["unshortcuts", session] => {
                self.share.unbind_shortcuts((*session).to_owned());
                self.acknowledge()
            }
            ["destroy", name] => {
                self.sources
                    .remove(*name)
                    .ok_or_else(|| format!("unknown source {name}"))?
                    .destroy();
                self.acknowledge()
            }
            ["await", prefix] => self.await_event(prefix),
            ["await-consent"] => self.await_consent(),
            ["consent", answer] => self.consent(answer),
            ["picker"] => self.picker(),
            ["unpicker"] => {
                if let Some(picker) = self.picker.take() {
                    picker.destroy();
                }

                self.state.picker = None;
                self.acknowledge()
            }
            _ => Ok(format!("error {}", words.first().unwrap_or(&""))),
        }
    }

    /// Block until an event token starting with `prefix` arrives; replies with it.
    fn await_event(&mut self, prefix: &str) -> Outcome<String> {
        loop {
            if let Some(token) = self
                .state
                .events
                .iter()
                .find(|token| token.starts_with(prefix))
            {
                return Ok(format!("event {token}"));
            }

            self.queue.blocking_dispatch(&mut self.state)?;
        }
    }

    /// Block until a consent dialog is open, for clients that ask while starting up.
    fn await_consent(&mut self) -> Outcome<String> {
        while self.state.consents.is_empty() {
            self.queue.blocking_dispatch(&mut self.state)?;
        }

        Ok("ok".to_owned())
    }

    /// Answer the oldest open consent dialog: once, session, always or deny.
    fn consent(&mut self, answer: &str) -> Outcome<String> {
        let answer = match answer {
            "once" => Answer::Once,
            "session" => Answer::Session,
            "always" => Answer::Always,
            "deny" => Answer::Deny,
            other => return Err(format!("unknown answer {other}").into()),
        };

        let consent = self
            .state
            .consents
            .pop_front()
            .ok_or("no consent dialog open")?;

        consent.answer(answer);

        self.acknowledge()
    }

    /// Roundtrip so wm has handled the request, then reply `ok`.
    fn acknowledge(&mut self) -> Outcome<String> {
        self.queue.roundtrip(&mut self.state)?;

        Ok("ok".to_owned())
    }

    fn source_named(&self, name: &str) -> Outcome<&WmShareSourceV1> {
        self.sources
            .get(name)
            .ok_or_else(|| format!("unknown source {name}").into())
    }

    fn stream(&self, name: &str) -> Outcome<&Stream> {
        self.state
            .streams
            .get(name)
            .ok_or_else(|| format!("unknown session {name}").into())
    }

    fn source(&mut self, name: &str, kind: &str, arguments: &[&str]) -> Outcome<String> {
        let handle = self.queue.handle();
        let share = &self.share;

        let source = match (kind, arguments) {
            ("output", [output]) => share.output_source((*output).to_owned(), &handle, ()),
            ("region", [output, x, y, width, height, pin]) => share.region_source(
                (*output).to_owned(),
                x.parse()?,
                y.parse()?,
                width.parse()?,
                height.parse()?,
                pin.parse()?,
                &handle,
                (),
            ),
            ("ultrawide", [output, part]) => {
                share.ultrawide_source((*output).to_owned(), enum_arg(part)?, &handle, ())
            }
            ("switchable", [inner]) => {
                share.switchable_source(self.source_named(inner)?, &handle, ())
            }
            ("thumbnail", [inner, max_width, max_height]) => share.thumbnail_source(
                self.source_named(inner)?,
                max_width.parse()?,
                max_height.parse()?,
                &handle,
                (),
            ),
            ("still", [inner]) => share.still_source(self.source_named(inner)?, &handle, ()),
            ("toplevel", [toplevel]) => share.toplevel_source(toplevel.parse()?, &handle, ()),
            _ => return Ok(format!("error source {kind}")),
        };

        self.sources.insert(name.to_owned(), source);

        self.acknowledge()
    }

    /// `session NAME SOURCE CURSOR SIZEMODE SW SH [APP_ID [LABEL]]`.
    fn session(&mut self, arguments: &[&str]) -> Outcome<String> {
        let [name, source, cursor, size_mode, width, height, labels @ ..] = arguments else {
            return Ok("error session".to_owned());
        };

        let app_id = labels.first().copied().unwrap_or("test");
        let label = labels.get(1).copied().unwrap_or("test");

        let session = self.share.create_session(
            self.source_named(source)?,
            enum_arg(cursor)?,
            enum_arg(size_mode)?,
            width.parse()?,
            height.parse()?,
            app_id.to_owned(),
            label.to_owned(),
            &self.queue.handle(),
            (*name).to_owned(),
        );

        self.state
            .streams
            .insert((*name).to_owned(), Stream::new(session));

        while self.stream(name)?.negotiating {
            self.queue.blocking_dispatch(&mut self.state)?;
        }

        let stream = self.stream(name)?;

        if let Some(reason) = stream.stopped {
            return Ok(format!("stopped {name} reason={reason}"));
        }

        Ok(negotiated(name, stream.serial, &stream.agreed))
    }

    fn picker(&mut self) -> Outcome<String> {
        self.state.picker = Some(PickerView::default());
        self.picker = Some(self.share.get_picker(&self.queue.handle(), ()));

        while self
            .state
            .picker
            .as_ref()
            .is_some_and(|view| view.batches == 0)
        {
            self.queue.blocking_dispatch(&mut self.state)?;
        }

        let view = self.state.picker.as_ref().ok_or("picker gone")?;

        Ok(format!(
            "picker outputs={} toplevels={} last_region={}",
            view.outputs.join(";"),
            view.toplevels.join(";"),
            view.last_region
        ))
    }

    /// List every unread event; frame deliveries stay listed until `wait` takes them.
    fn poll(&mut self) -> Outcome<String> {
        self.queue.roundtrip(&mut self.state)?;
        let tokens = std::mem::take(&mut self.state.events);

        self.state.events = tokens
            .iter()
            .filter(|token| token.starts_with("ready:") || token.starts_with("failed:"))
            .cloned()
            .collect();

        Ok(["events".to_owned()]
            .into_iter()
            .chain(tokens)
            .collect::<Vec<_>>()
            .join(" "))
    }
}

impl Stream {
    fn new(session: wm_share_session_v1::WmShareSessionV1) -> Self {
        Self {
            session,
            offer: Offer::default(),
            agreed: Offer::default(),
            serial: 0,
            negotiating: true,
            stopped: None,
            pool: None,
            pools_made: 0,
            damage: Vec::new(),
        }
    }
}

fn negotiated(name: &str, serial: u32, offer: &Offer) -> String {
    let formats: Vec<String> = offer
        .formats
        .iter()
        .map(|fourcc| String::from_utf8_lossy(&fourcc.to_le_bytes()).into_owned())
        .collect();

    let modifiers: Vec<String> = offer
        .modifiers
        .iter()
        .map(|(fourcc, modifier)| {
            let name = String::from_utf8_lossy(&fourcc.to_le_bytes()).into_owned();
            format!("{name}:{modifier:#x}")
        })
        .collect();

    format!(
        "negotiated {name} serial={serial} stream={} max={} formats={} modifiers={} policy={},{}",
        offer.stream,
        offer.max,
        formats.join(","),
        modifiers.join(","),
        offer.share_dmabuf,
        offer.keepalive_ms
    )
}
