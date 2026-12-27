use super::*;

impl Probe {
    pub(crate) fn wait_configure(
        &mut self,
        queue: &mut wayland_client::EventQueue<Self>,
        xdg: xdg_surface::XdgSurface,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.waiting = Some(xdg);
        progress::until(queue, self, "initial window configure", |probe| {
            Ok(probe.waiting.is_none())
        })
    }
}

#[test]
fn old_window_configure_cannot_release_the_new_role() {
    struct Registry;
    delegate_noop!(Registry: ignore wl_registry::WlRegistry);

    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let queue = conn.new_event_queue::<Probe>();
    let handle = &queue.handle();
    let registry_queue = conn.new_event_queue::<Registry>();
    let registry = conn.display().get_registry(&registry_queue.handle(), ());
    let compositor: wl_compositor::WlCompositor = registry.bind(1, 4, handle, ());
    let base: xdg_wm_base::XdgWmBase = registry.bind(2, 1, handle, ());

    let role = || base.get_xdg_surface(&compositor.create_surface(handle, ()), handle, ());
    let first = role();
    let second = role();
    let mut probe = Probe {
        waiting: Some(second.clone()),
        ..Default::default()
    };
    let event = |state: &mut Probe, xdg| {
        Probe::event(
            state,
            xdg,
            xdg_surface::Event::Configure { serial: 1 },
            &(),
            &conn,
            handle,
        );
    };

    event(&mut probe, &first);
    assert_eq!(probe.waiting, Some(second.clone()));
    event(&mut probe, &second);
    event(&mut probe, &first);
    assert!(probe.waiting.is_none());
}
