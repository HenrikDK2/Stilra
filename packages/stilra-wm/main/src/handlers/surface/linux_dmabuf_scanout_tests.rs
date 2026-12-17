use super::*;
use crate::handlers::linux_dmabuf::FORMATS;
use std::{os::unix::net::UnixStream, sync::Arc};
use wayland_client::{Connection, EventQueue, QueueHandle, protocol::wl_registry};
use wayland_protocols::wp::linux_dmabuf::zv1::{
    client::{
        zwp_linux_dmabuf_feedback_v1 as client_feedback, zwp_linux_dmabuf_v1 as client_manager,
    },
    server::zwp_linux_dmabuf_v1 as manager,
};
use wayland_server::{Client, DataInit, Display, DisplayHandle, New};

type Shared = Arc<Feedback>;

/// What a client sees of one feedback: tranches as (target, scanout flag, indices).
type Seen = (Vec<u8>, bool, Vec<u16>);

#[derive(Default)]
struct Server {
    sent: Option<(Vec<u16>, Vec<u8>)>,
}

impl wayland_server::GlobalDispatch<manager::ZwpLinuxDmabufV1, Shared> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<manager::ZwpLinuxDmabufV1>,
        data: &Shared,
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, data.clone());
    }
}

impl wayland_server::Dispatch<manager::ZwpLinuxDmabufV1, Shared> for Server {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &manager::ZwpLinuxDmabufV1,
        req: manager::Request,
        data: &Shared,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetDefaultFeedback { id } = req {
            let obj = init.init(id, ());
            let scanout = state.sent.take();
            let tranche = scanout
                .as_ref()
                .map(|(indices, target)| Tranche { indices, target });
            data.send_with(obj, tranche);
        }
    }
}

impl wayland_server::Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        _: feedback::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

#[derive(Default)]
struct Probe {
    manager: Option<client_manager::ZwpLinuxDmabufV1>,
    main: Vec<u8>,
    open: Seen,
    tranches: Vec<Seen>,
    done: bool,
}

impl wayland_client::Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
            && interface == "zwp_linux_dmabuf_v1"
        {
            state.manager = Some(registry.bind(name, 4, queue, ()));
        }
    }
}

wayland_client::delegate_noop!(Probe: ignore client_manager::ZwpLinuxDmabufV1);

impl wayland_client::Dispatch<client_feedback::ZwpLinuxDmabufFeedbackV1, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &client_feedback::ZwpLinuxDmabufFeedbackV1,
        event: client_feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use client_feedback::{Event, TrancheFlags};

        match event {
            Event::MainDevice { device } => state.main = device,
            Event::TrancheTargetDevice { device } => state.open.0 = device,
            Event::TrancheFlags { flags } => {
                state.open.1 = flags == wayland_client::WEnum::Value(TrancheFlags::Scanout);
            }
            Event::TrancheFormats { indices } => {
                state.open.2 = indices
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_ne_bytes(*pair))
                    .collect();
            }
            Event::TrancheDone => state.tranches.push(std::mem::take(&mut state.open)),
            Event::Done => state.done = true,
            _ => {}
        }
    }
}

fn request(indices: Option<(Vec<u16>, Vec<u8>)>) -> Probe {
    let display = Display::<Server>::new().unwrap();
    let (server, client) = UnixStream::pair().unwrap();
    client.set_nonblocking(true).unwrap();
    display
        .handle()
        .insert_client(server, Arc::new(()))
        .unwrap();
    let feedback = Arc::new(Feedback::with_formats(FORMATS.to_vec()).unwrap());
    display
        .handle()
        .create_global::<Server, manager::ZwpLinuxDmabufV1, _>(4, feedback);
    let connection = Connection::from_socket(client).unwrap();
    let mut queue: EventQueue<Probe> = connection.new_event_queue();
    connection.display().get_registry(&queue.handle(), ());
    let (mut display, mut server, mut probe) =
        (display, Server { sent: indices }, Probe::default());
    let handle = queue.handle();
    let mut pump = |probe: &mut Probe| {
        connection.flush().unwrap();
        display.dispatch_clients(&mut server).unwrap();
        display.flush_clients().unwrap();
        crate::testing::wayland::dispatch_available(&mut queue, probe).unwrap();
    };
    pump(&mut probe);
    pump(&mut probe);
    probe
        .manager
        .as_ref()
        .unwrap()
        .get_default_feedback(&handle, ());
    pump(&mut probe);
    pump(&mut probe);
    probe
}

#[stilra_unit::test]
fn default_feedback_is_one_general_tranche() {
    let probe = request(None);

    assert!(probe.done);
    assert_eq!(probe.tranches.len(), 1);
    assert!(!probe.tranches[0].1);
    assert_eq!(probe.tranches[0].0, probe.main);
    assert_eq!(probe.tranches[0].2.len(), FORMATS.len());
}

#[stilra_unit::test]
fn scanout_tranche_comes_first_flagged_and_aimed_at_the_display_device() {
    let display = 0x0123_4567_u64.to_ne_bytes().to_vec();
    let probe = request(Some((vec![0, 2], display.clone())));

    assert!(probe.done);
    assert_eq!(probe.tranches.len(), 2);
    assert_eq!(probe.tranches[0], (display, true, vec![0, 2]));
    assert!(!probe.tranches[1].1);
    assert_eq!(probe.tranches[1].0, probe.main);
    assert_eq!(probe.tranches[1].2.len(), FORMATS.len());
}

#[stilra_unit::test]
fn candidacy_must_hold_for_the_debounce_before_it_is_sent() {
    let mut counter = Debounce::default();

    for frame in 0..DEBOUNCE_FRAMES {
        assert!(counter.observe(vec![1, 2]).is_none(), "frame {frame}");
    }

    assert_eq!(counter.observe(vec![1, 2]), Some(&[1, 2][..]));
    assert!(counter.observe(vec![1, 2]).is_none(), "already sent");

    // A flicker restarts the count and leaves what the client holds alone.
    assert!(counter.observe(vec![1]).is_none());

    for _ in 0..DEBOUNCE_FRAMES {
        assert!(counter.observe(vec![1, 2]).is_none());
    }

    // Withdrawal is debounced alike and then sends the plain table.
    for _ in 0..=DEBOUNCE_FRAMES {
        assert!(counter.observe(vec![]).is_none() || counter.sent.is_empty());
    }

    assert!(counter.sent.is_empty());
}
