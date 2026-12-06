//! Request a compositor activation token without blocking the event loop.

use std::sync::Mutex;

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_seat::WlSeat, wl_surface::WlSurface},
};

use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self as token, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};

use crate::Globals;

type Callback<D> = Box<dyn FnOnce(&mut D, &str) + Send + Sync>;

#[doc(hidden)]
pub struct PendingActivation<D>(Mutex<Option<Callback<D>>>);

/// Optional xdg-activation binding for a client that starts other apps.
///
/// ```ignore
/// let Some(activation) = Activation::bind(&globals, &queue) else { return };
/// activation.request(seat, serial, Some(surface), "foot", |app, token| {
///     app.start_editor(token);
/// });
/// ```
pub struct Activation<D> {
    protocol: XdgActivationV1,
    queue: QueueHandle<D>,
}

impl<D: 'static> Activation<D>
where
    D: Dispatch<XdgActivationV1, ()> + Dispatch<XdgActivationTokenV1, PendingActivation<D>>,
{
    pub fn bind(globals: &Globals, queue: &QueueHandle<D>) -> Option<Self> {
        Some(Self {
            protocol: globals.bind(queue, 1).ok()?,
            queue: queue.clone(),
        })
    }

    pub fn request(
        &self,
        seat: &WlSeat,
        serial: u32,
        surface: Option<&WlSurface>,
        app_id: &str,
        done: impl FnOnce(&mut D, &str) + Send + Sync + 'static,
    ) {
        let token = self.protocol.get_activation_token(
            &self.queue,
            PendingActivation(Mutex::new(Some(Box::new(done)))),
        );
        token.set_serial(serial, seat);
        token.set_app_id(app_id.to_owned());

        if let Some(surface) = surface {
            token.set_surface(surface);
        }

        token.commit();
    }
}

impl<D: Dispatch<XdgActivationV1, ()>> Dispatch<XdgActivationV1, (), D> for Activation<D> {
    fn event(
        _: &mut D,
        _: &XdgActivationV1,
        _: <XdgActivationV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<XdgActivationTokenV1, PendingActivation<D>, D> for Activation<D>
where
    D: Dispatch<XdgActivationTokenV1, PendingActivation<D>>,
{
    fn event(
        state: &mut D,
        proxy: &XdgActivationTokenV1,
        event: token::Event,
        pending: &PendingActivation<D>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let token::Event::Done { token } = event else {
            return;
        };

        proxy.destroy();
        let done = pending.0.lock().unwrap().take();

        if let Some(done) = done {
            done(state, &token);
        }
    }
}

#[doc(hidden)]
pub use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1 as token_protocol, xdg_activation_v1 as protocol,
};

/// Delegate xdg-activation events for a state that uses [Activation].
#[macro_export]
macro_rules! delegate_activation {
    ($state:ty) => {
        const _: () = {
            use $crate::activation::{
                Activation, PendingActivation, protocol::XdgActivationV1,
                token_protocol::XdgActivationTokenV1,
            };
            $crate::wayland_client::delegate_dispatch! {
                $state: [XdgActivationV1: ()] => Activation<$state>
            }
            $crate::wayland_client::delegate_dispatch! {
                $state: [XdgActivationTokenV1: PendingActivation<$state>] => Activation<$state>
            }
        };
    };
}
