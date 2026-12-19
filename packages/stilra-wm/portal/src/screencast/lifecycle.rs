//! Session lifecycle after Start: picker outcomes, stream events, closes.
use super::{
    GrantNotice, PendingStart, Phase, RESPONSE_CANCELLED, RESPONSE_OTHER, RESPONSE_SUCCESS,
    SESSION, ScreenCast, Services, response,
};

use crate::{
    grants::{self, Grant, Persist, source::Selection},
    picker::PickOutcome,
    streams::{StreamEvent, StreamInfo, StreamRequest},
};

use std::io;
use stilra_dbus::{Message, Type, Value, notification::error_notice};

#[cfg(test)]
mod tests;

impl ScreenCast {
    /// Cancel starts still relying on a revoked grant. Active shares have their
    /// own stop control; fresh picker decisions do not rely on an old grant.
    pub fn revoke_grant(&mut self, id: &str) -> Vec<(u64, Message)> {
        self.sessions
            .values_mut()
            .filter_map(|session| {
                let pending = session.pending.as_ref()?;
                if pending.grant.as_deref() != Some(id) {
                    return None;
                }

                let pending = session.pending.take()?;
                session.phase = Phase::Selected;
                Some((session.ticket, pending.call))
            })
            .collect()
    }

    /// Request.Close on a pending Start: abandon it; the session stays selected.
    pub(super) fn close_request(
        &mut self,
        handle: &str,
        services: &mut Services,
    ) -> io::Result<()> {
        let Some(session) = self.sessions.values_mut().find(|session| {
            session
                .pending
                .as_ref()
                .is_some_and(|pending| pending.handle == handle)
        }) else {
            return Ok(());
        };

        services.picker.close(session.ticket);
        services.streams.stop(session.ticket);
        session.phase = Phase::Selected;

        let pending = session.pending.take().expect("matched a pending start");

        services
            .bus
            .send(response(&pending.call, RESPONSE_CANCELLED, vec![]))
    }

    /// Session.Close from the frontend: stop everything, no Closed signal.
    pub(super) fn close_session(&mut self, path: &str, services: &mut Services) -> io::Result<()> {
        let Some(session) = self.sessions.remove(path) else {
            return Ok(());
        };

        services.picker.close(session.ticket);
        services.streams.stop(session.ticket);

        match session.pending {
            Some(pending) => services
                .bus
                .send(response(&pending.call, RESPONSE_OTHER, vec![])),
            None => Ok(()),
        }
    }

    /// The frontend left the bus: its sessions and open calls are void.
    pub fn close_all(&mut self, services: &mut Services) {
        for session in std::mem::take(&mut self.sessions).into_values() {
            services.picker.close(session.ticket);
            services.streams.stop(session.ticket);
        }
    }

    fn session_path(&self, ticket: u64) -> Option<String> {
        self.sessions
            .iter()
            .find(|(_, session)| session.ticket == ticket)
            .map(|(path, _)| path.clone())
    }

    pub fn pick_outcome(
        &mut self,
        ticket: u64,
        outcome: PickOutcome,
        services: &mut Services,
    ) -> io::Result<()> {
        let Some(path) = self.session_path(ticket) else {
            return Ok(());
        };

        let session = self.sessions.get_mut(&path).expect("path from lookup");

        if session.phase != Phase::Picking {
            return Ok(());
        }

        stilra_app::profiling::milestone("service:portal-picker-result", [ticket, 0, 0]);

        let code = match outcome {
            PickOutcome::Chosen { selection, persist } => {
                let persist = session.persist(persist, services.remember);
                let pending = session.pending.as_mut().expect("picking session waits");
                let cursor_mode = session
                    .request
                    .as_ref()
                    .map_or(1, |request| request.cursor_mode);

                pending.persist = persist;
                pending.selection = Some(selection.clone());
                session.phase = Phase::Starting;

                services.streams.start(StreamRequest {
                    ticket,
                    app_id: session.app_id.clone(),
                    selection,
                    cursor_mode,
                });

                return Ok(());
            }
            PickOutcome::Cancelled => RESPONSE_CANCELLED,
            // A color pick never belongs to a ScreenCast session.
            PickOutcome::Failed => {
                stilra_log::warn!(
                    "app",
                    "wm-portal: Start failed: the source picker could not open (no wm link or overlay)"
                );
                RESPONSE_OTHER
            }
            PickOutcome::Color(_) => RESPONSE_OTHER,
        };

        session.phase = Phase::Selected;

        let pending = session.pending.take().expect("picking session waits");

        services.bus.send(response(&pending.call, code, vec![]))
    }

    pub fn stream_event(&mut self, event: StreamEvent, services: &mut Services) -> io::Result<()> {
        let ticket = match &event {
            StreamEvent::Notice { body, .. } => {
                let notice = error_notice("Screen sharing", "", "Screen sharing failed", body);
                return services.bus.send(notice);
            }
            StreamEvent::Started { ticket, .. }
            | StreamEvent::Failed { ticket }
            | StreamEvent::Ended { ticket } => *ticket,
        };

        let Some(path) = self.session_path(ticket) else {
            return Ok(());
        };

        let session = self.sessions.get_mut(&path).expect("path from lookup");

        match event {
            StreamEvent::Started { streams, .. } if session.phase == Phase::Starting => {
                let pending = session.pending.take().expect("starting session waits");

                if pending
                    .grant
                    .as_ref()
                    .is_some_and(|id| services.grants.find(id, &session.app_id).is_none())
                {
                    session.phase = Phase::Selected;
                    services.streams.stop(ticket);
                    return services
                        .bus
                        .send(response(&pending.call, RESPONSE_CANCELLED, vec![]));
                }

                session.phase = Phase::Started;

                let app_key = session.app_id.clone();

                if !app_key.is_empty()
                    && let Some(selection) = &pending.selection
                {
                    if !self.last_source.contains_key(&app_key)
                        && self.last_source.len() >= super::MAX_LAST_SOURCES
                    {
                        self.last_source.pop_first();
                    }
                    self.last_source
                        .insert(app_key.clone(), selection.source.clone());
                }

                finish_start(pending, app_key, &streams, services)
            }
            StreamEvent::Failed { .. } if session.phase == Phase::Starting => {
                stilra_log::warn!(
                    "app",
                    "wm-portal: Start failed: the stream ended before it started (no producer, PipeWire or format failure)"
                );
                let pending = session.pending.take().expect("starting session waits");

                session.phase = Phase::Selected;
                services
                    .bus
                    .send(response(&pending.call, RESPONSE_OTHER, vec![]))
            }
            StreamEvent::Ended { .. } if session.phase == Phase::Started => {
                self.sessions.remove(&path);

                services
                    .bus
                    .send(Message::signal(&path, SESSION, "Closed", vec![]))
            }
            _ => Ok(()),
        }
    }
}

/// Stores or refreshes the grant, then replies to Start with the streams.
fn finish_start(
    pending: PendingStart,
    app_key: String,
    streams: &[StreamInfo],
    services: &mut Services,
) -> io::Result<()> {
    let mut selection = pending.selection.expect("starting session has a selection");
    let label = selection.source.label();
    let mut results = vec![("streams".to_owned(), streams_value(streams))];

    selection.source.forget_handle();
    let grant = pending.persist.and_then(|persist| {
        let id = store_grant(
            pending.grant,
            &app_key,
            selection,
            persist,
            services.grants,
            services.notices,
        )?;

        Some((id, persist))
    });

    let persist_mode = grant.as_ref().map_or(0, |(_, persist)| *persist as u32);

    results.push(("persist_mode".into(), Value::U32(persist_mode)));

    if let Some((id, persist)) = grant {
        results.push(("restore_data".into(), grants::restore_data(&id, &label)));

        services.notices.push(GrantNotice::Added {
            id,
            app_key,
            label,
            persist,
        });
    }

    services
        .bus
        .send(response(&pending.call, RESPONSE_SUCCESS, results))
}

/// Refreshes a live restored grant, or stores a new picker decision. A revoked
/// restored grant must never be replaced with fresh remembered permission.
fn store_grant(
    restored: Option<String>,
    app_key: &str,
    selection: Selection,
    persist: Persist,
    grants: &mut grants::Grants,
    notices: &mut Vec<GrantNotice>,
) -> Option<String> {
    if let Some(id) = restored {
        return grants.touch(&id, persist).then_some(id);
    }

    let added = grants.add(Grant {
        app_key: app_key.into(),
        selection,
        persist,
        last_used: grants::now(),
    })?;

    for id in added.replaced {
        notices.push(GrantNotice::Removed { id });
    }

    Some(added.id)
}

/// `a(ua{sv})`: node id with position, size, source_type, pipewire-serial.
fn streams_value(streams: &[StreamInfo]) -> Value {
    let pair =
        |(first, second): (i32, i32)| Value::Struct(vec![Value::I32(first), Value::I32(second)]);

    let entries = streams.iter().enumerate().map(|(index, stream)| {
        let properties = Value::dict_sv([
            ("position".into(), pair(stream.position)),
            ("size".into(), pair(stream.size)),
            ("source_type".into(), Value::U32(stream.source_type)),
            ("pipewire-serial".into(), Value::U64(stream.serial)),
            (
                "mapping_id".into(),
                Value::String(format!("wm-{}-{index}", stream.node_id)),
            ),
        ]);

        Value::Struct(vec![Value::U32(stream.node_id), properties])
    });

    let entry_type = Type::Struct(vec![Type::Basic('u'), dict_type()]);

    Value::Array(entry_type, entries.collect())
}

fn dict_type() -> Type {
    Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )))
}
