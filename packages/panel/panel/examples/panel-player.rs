//! Private MPRIS peer for the panel title pixel flow.
use std::os::fd::AsFd;
use stilra_dbus::{Connection, Kind, Value};
use stilra_sys::event::Poll;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let title = std::env::args().nth(1).ok_or("missing fixture title")?;
    let mut bus = Connection::session()?;
    let poll = Poll::new()?;
    bus.request_name("org.mpris.MediaPlayer2.PanelFlow", 4)?;
    poll.watch(bus.as_fd(), 1)?;

    loop {
        poll.interest(bus.as_fd(), 1, true, bus.wants_write())?;
        poll.wait()?;
        bus.flush()?;

        for message in bus.poll_read()? {
            if message.kind != Kind::Call || message.member.as_deref() != Some("GetAll") {
                continue;
            }

            let metadata = Value::dict_sv([("xesam:title".into(), Value::String(title.clone()))]);
            let properties = Value::dict_sv([
                ("Metadata".into(), metadata),
                ("PlaybackStatus".into(), Value::String("Playing".into())),
            ]);
            bus.send(message.reply(vec![properties]))?;
        }
    }
}
