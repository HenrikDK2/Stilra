//! Messages of a [`Session`] on its socket.

use super::{Purpose, Session, Stream, props};
use crate::{APPLICATION_ID_KEY, APPLICATION_NAME_KEY, Identity};
use std::io::{self, ErrorKind, Read, Write};
use stilra_pipewire::{
    Error,
    frame::{self, MAX_PAYLOAD_SIZE},
    pod::ids::{param, param_info},
    protocol::{
        CLIENT_ID, CLIENT_NODE_FACTORY, CORE_ID, ClientMessage, ClientNodeEvent, CoreEvent,
        DaemonEvent, Interface, NodeInfo, ParamInfo, Props, decode,
        flags::{node_change, node_update},
    },
};

const READ_CHUNK: usize = 8192;

fn failed(error: Error) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, error)
}

impl Session {
    /// Reads ready messages. An error ends the connection.
    pub fn dispatch(&mut self) -> io::Result<()> {
        self.flush()?;
        let mut chunk = [0; READ_CHUNK];

        loop {
            // Descriptors that come along belong to playback and are closed unseen.
            match self.socket.read(&mut chunk) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => self.input.extend(&chunk[..count]),
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
            self.messages()?;
        }

        self.flush()
    }

    pub(super) fn messages(&mut self) -> io::Result<()> {
        let input = std::mem::take(&mut self.input);
        let mut used = 0;

        while let Some(message) = frame::decode(&input[used..], MAX_PAYLOAD_SIZE).map_err(failed)? {
            used += message.consumed;
            self.message(&message)?;
        }

        self.input = input;
        self.input.drain(..used);

        Ok(())
    }

    fn message(&mut self, message: &frame::Frame<'_>) -> io::Result<()> {
        let id = message.header.object_id;
        let interface = match id {
            CORE_ID => Interface::Core,
            CLIENT_ID => Interface::Client,
            _ => Interface::ClientNode,
        };
        let event = match decode(message, interface) {
            Ok(message) => message.event,
            Err(Error::UnknownOpcode { .. }) => return Ok(()),
            Err(error) => return Err(failed(error)),
        };

        match event {
            DaemonEvent::Core(CoreEvent::Ping { id, seq }) => {
                self.send(&ClientMessage::Pong { id, seq })
            }
            // A stream closed here can still draw an error about itself.
            DaemonEvent::Core(CoreEvent::Error { id, res, .. })
                if id == CORE_ID || self.streams.iter().any(|stream| stream.id == id) =>
            {
                Err(io::Error::from_raw_os_error(res.saturating_neg()))
            }
            DaemonEvent::ClientNode(ClientNodeEvent::SetParam {
                id: param::PROPS,
                param: Some(object),
                ..
            }) => match props::read(&object) {
                Some(level) => self.told(id, level),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }

    pub(super) fn open(&mut self, app: Identity, purpose: Purpose) -> io::Result<()> {
        let id = self.next;
        self.next += 1;
        let mut names = vec![
            ("node.name", "stilra-volume"),
            ("media.class", "Stream/Output/Audio"),
            ("node.autoconnect", "false"),
        ];
        names.extend(app.id.as_deref().map(|id| (APPLICATION_ID_KEY, id)));
        names.extend(app.name.as_deref().map(|name| (APPLICATION_NAME_KEY, name)));

        self.send(&ClientMessage::CreateObject {
            factory_name: CLIENT_NODE_FACTORY,
            interface_type: Interface::ClientNode.type_name(),
            version: Interface::ClientNode.version(),
            props: &names,
            new_id: id,
        })?;
        self.update(id, node_change::FLAGS | node_change::PROPS, &names, None, 0)?;
        self.streams.push(Stream { id, app, purpose });

        Ok(())
    }

    /// Shows the session manager the chosen level as the one the stream has.
    pub(super) fn publish(&mut self, id: u32) -> io::Result<()> {
        let stream = self.streams.iter_mut().find(|stream| stream.id == id);
        let Some(Stream {
            purpose: Purpose::Write { level, serial, .. },
            ..
        }) = stream
        else {
            return Ok(());
        };

        // A changed serial bit makes others read the parameter again.
        *serial ^= param_info::SERIAL;
        let serial = *serial;
        let bytes = props::write(level).map_err(failed)?;

        self.update(id, 0, &[], Some(&bytes), serial)
    }

    fn update(
        &mut self,
        id: u32,
        change: u64,
        names: Props<'_>,
        level: Option<&[u8]>,
        serial: u32,
    ) -> io::Result<()> {
        let pods: Vec<_> = level
            .map(props::pod)
            .transpose()
            .map_err(failed)?
            .into_iter()
            .collect();
        let info = NodeInfo {
            max_input_ports: 0,
            max_output_ports: 0,
            change_mask: change | node_change::PARAMS,
            flags: 0,
            props: names,
            params: &[ParamInfo {
                id: param::PROPS,
                // Readable without a value, WirePlumber asks for it, takes the error and can
                // leave the stream half set up forever.
                flags: match level {
                    Some(_) => param_info::READWRITE | serial,
                    None => param_info::WRITE,
                },
            }],
        };

        self.send(&ClientMessage::NodeUpdate {
            node: id,
            change_mask: node_update::PARAMS | node_update::INFO,
            params: &pods,
            info: Some(&info),
        })
    }

    pub(super) fn close(&mut self, id: u32) -> io::Result<()> {
        self.streams.retain(|stream| stream.id != id);

        self.send(&ClientMessage::Destroy { id })
    }

    pub(super) fn send(&mut self, message: &ClientMessage<'_>) -> io::Result<()> {
        self.encoder
            .encode(&mut self.output, message)
            .map(drop)
            .map_err(failed)
    }

    pub(super) fn flush(&mut self) -> io::Result<()> {
        while !self.output.is_empty() {
            match self.socket.write(&self.output) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(count) => {
                    self.output.drain(..count);
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(())
    }
}
