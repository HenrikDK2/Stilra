use super::*;
use std::{io::ErrorKind, sync::Arc};
use stilra_dbus::{Connection, testing::TestBus};
use stilra_sys::event::Poll;

// Each test scripts its own sequence of successful or failed AddMatch submissions.
thread_local! {
    static ATTEMPTS: Cell<usize> = const { Cell::new(0) };
    static FAILURES: Cell<&'static [(usize, ErrorKind)]> = const { Cell::new(&[]) };
}

type Events = Vec<(usize, usize)>;

struct Probe(usize);

impl Service for Probe {
    type Event = ();
    const BUS: ServiceBus = ServiceBus::Session;

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        bus.add_match("type='signal',interface='org.example.Probe'")?;
        let attempt = ATTEMPTS.get() + 1;
        ATTEMPTS.set(attempt);

        for &(index, kind) in FAILURES.get() {
            if attempt == index {
                return Err(kind.into());
            }
        }

        Ok(Self(attempt))
    }

    fn on_message(&mut self, _: &mut Connection, _: &mut Message) -> io::Result<()> {
        Err(ErrorKind::InvalidData.into())
    }
}

fn transport(daemon: &TestBus) -> ReconnectingBus {
    daemon.reconnecting_session(Arc::new(Poll::new().unwrap()), SESSION_TOKEN)
}

fn prepare(
    daemon: &TestBus,
    failures: &'static [(usize, ErrorKind)],
) -> SystemBus<'static, Events> {
    ATTEMPTS.set(0);
    FAILURES.set(failures);
    SystemBus {
        bus: Rc::new(RefCell::new(transport(daemon))),
        listeners: Vec::new(),
    }
}

// Replace the shared transport at the same boundary as a socket reconnection.
fn reconnect(
    shared: &mut SystemBus<'_, Events>,
    daemon: &TestBus,
    events: &mut Events,
) -> io::Result<()> {
    shared.publish(events, Update::Clear)?;
    shared.bus.replace(transport(daemon));
    assert!(shared.bus.borrow_mut().start()?);
    shared.reconnected(events)
}

#[test]
fn failed_attachment_preserves_error_without_replaying_registrations() {
    let daemon = TestBus::start().expect("private session bus");
    let mut shared = prepare(&daemon, &[(1, ErrorKind::PermissionDenied)]);
    let handle = shared.subscribe::<Probe>();

    for _ in 0..100 {
        assert_eq!(
            handle.start().unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
    }

    assert_eq!(ATTEMPTS.get(), 1);
    assert!(handle.state(|_| ()).is_none());
    assert_eq!(
        handle.command(|_, _| Ok(())).unwrap_err().kind(),
        ErrorKind::NotConnected
    );

    reconnect(&mut shared, &daemon, &mut Vec::new()).unwrap();
    handle.start().unwrap();
    handle.command(|_, _| handle.start()).unwrap();
    assert_eq!(handle.state(|probe| probe.0), Some(2));
    assert_eq!(ATTEMPTS.get(), 2);
}

#[test]
fn reconnect_finishes_siblings_before_notifying_successes_and_returns_first_error() {
    let daemon = TestBus::start().expect("private session bus");
    let mut shared = prepare(
        &daemon,
        &[(4, ErrorKind::InvalidInput), (6, ErrorKind::BrokenPipe)],
    );
    let mut events = Vec::new();
    let handles = [0, 1, 2].map(|index| {
        let handle = shared.subscribe::<Probe>();
        handle.on_event(move |events, event| {
            if matches!(event, ServiceEvent::Reconnected) {
                events.push((index, ATTEMPTS.get()));
            }
        });
        handle.start().unwrap();
        handle
    });
    let dormant = shared.subscribe::<Probe>();
    drop(shared.subscribe::<Probe>());

    let error = reconnect(&mut shared, &daemon, &mut events).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidInput);
    assert_eq!(events, [(1, 6)]);
    assert_eq!(
        handles[0].start().unwrap_err().kind(),
        ErrorKind::InvalidInput
    );
    assert_eq!(
        handles[2].start().unwrap_err().kind(),
        ErrorKind::BrokenPipe
    );
    assert_eq!(handles[1].command(|model, _| Ok(model.0)).unwrap(), 5);
    assert_eq!(ATTEMPTS.get(), 6);

    events.clear();
    reconnect(&mut shared, &daemon, &mut events).unwrap();
    assert_eq!(events, [(0, 9), (1, 9), (2, 9)]);
    assert!(dormant.state(|_| ()).is_none());
    assert_eq!(shared.listeners.len(), 4);
}

#[test]
fn message_delivery_still_stops_at_first_error() {
    let daemon = TestBus::start().expect("private session bus");
    let mut shared = prepare(&daemon, &[]);
    let first = shared.subscribe::<Probe>();
    let second = shared.subscribe::<Probe>();
    first.start().unwrap();
    second.start().unwrap();
    second.observe_messages(|_, _| panic!("should not receive the failed message"));

    let mut message = Message::bus("ListNames", Vec::new());
    let error = shared
        .publish(&mut Vec::new(), Update::Message(&mut message))
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
}

#[test]
fn pending_start_waits_for_a_connection_without_duplicating_attachment() {
    let mut shared = {
        let offline = TestBus::start().expect("private session bus");
        prepare(&offline, &[])
    };
    let handle = shared.subscribe::<Probe>();
    handle.start().unwrap();
    handle.start().unwrap();
    assert!(handle.state(|_| ()).is_none());
    assert_eq!(ATTEMPTS.get(), 0);

    let online = TestBus::start().expect("replacement session bus");
    reconnect(&mut shared, &online, &mut Vec::new()).unwrap();
    handle.start().unwrap();
    assert_eq!(handle.state(|probe| probe.0), Some(1));
    assert_eq!(ATTEMPTS.get(), 1);
}

#[cfg(feature = "system-services")]
#[test]
fn optional_services_register_without_opening_a_connection() {
    fn check<S: Service + 'static>(shared: &mut SystemBus<'static, Events>) {
        assert!(matches!(S::BUS, ServiceBus::System));
        let handle = shared.subscribe::<S>();
        assert!(handle.state(|_| ()).is_none());
        assert_eq!(
            handle.command(|_, _| Ok(())).unwrap_err().kind(),
            ErrorKind::NotConnected
        );
    }
    let daemon = TestBus::start().expect("private session bus");
    let mut shared = prepare(&daemon, &[]);
    check::<Bluetooth>(&mut shared);
    check::<Network>(&mut shared);
    check::<BatteryMonitor>(&mut shared);
}
