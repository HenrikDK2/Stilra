//! Event-loop runtime registrations (`Runtime<'static, App>`) for services,
//! flash writer, embedded viewer, LAN monitor, network mount service, and sharing watch.

use std::{io, sync::Arc};

use files_app_input::{
    network::service::{disconnect_message, failed},
    prelude::*,
};
use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use files_app_state::viewer::Embedded;
use files_network_ui::mount::MountService;
use files_sharing_ui::OwnerWatch;
use stilra_app::{
    Runtime, image_view::ImageLoader, system_bus::ServiceEvent, ui::widgets::ImageMotion,
};
use stilra_network_client::Network as LanManager;
use stilra_sys::eventfd::EventFd;

use super::App;

/// `animate` lets zooming glide; the preview itself always switches in place.
pub(in crate::app) fn attach_viewer(
    runtime: &mut Runtime<'static, App>,
    animate: bool,
) -> io::Result<Option<Embedded>> {
    if stilra_desktop::executable("stilra-image-viewer").is_none() {
        return Ok(None);
    }

    let loader = ImageLoader::with_motion(ImageMotion::embedded(animate))?;
    runtime.on_readable(loader.readiness(), |app, _| {
        if let Some(viewer) = &mut app.0.viewer
            && viewer.loader.receive(viewer.view.as_mut())?
        {
            app.0.trace.emit(format_args!("files-viewer-image-ready"));
            app.invalidate();
        }

        Ok(true)
    })?;
    Ok(Some(Embedded { loader, view: None }))
}

impl App {
    pub(in crate::app) fn register_devices(&mut self, runtime: &Runtime<'static, Self>) {
        self.register_gvfs(runtime);

        if let Ok(link) = runtime.prepare_service() {
            link.on_event(|app, event| app.0.devices_ready(event));
            link.observe_messages(|app, message| {
                if let Some(stilra_dbus::Value::String(interface)) = message.body.first()
                    && message.member.as_deref() == Some("PropertiesChanged")
                {
                    app.0
                        .trace
                        .emit(format_args!("files-device-property {interface}"));
                }
            });
            self.0.services.udisks = Some(link);
        }
    }

    pub(in crate::app) fn register_flash(
        &mut self,
        runtime: &mut Runtime<'_, Self>,
    ) -> io::Result<()> {
        let wake = Arc::new(EventFd::new(0, false)?);
        runtime.on_readable(wake.clone(), |app, wake| {
            wake.read()?;
            app.0.flash_update();
            Ok(true)
        })?;
        self.0.flash.wake = Some(wake);
        Ok(())
    }

    pub(in crate::app) fn register_lan(&mut self, runtime: &Runtime<'static, Self>) {
        let Ok(link) = runtime.prepare_service::<LanManager>() else {
            return;
        };
        link.on_event(|app, event| {
            let changed = match event {
                ServiceEvent::Message(changed) => changed,
                ServiceEvent::Disconnected(_) | ServiceEvent::Reconnected => true,
                ServiceEvent::BatchComplete => false,
            };
            if changed {
                app.0.lan_changed();
            }
        });
        self.0.network.lan = Some(link);
    }

    pub(in crate::app) fn register_network(&mut self, runtime: &Runtime<'static, Self>) {
        let link = match runtime.prepare_service::<MountService>() {
            Ok(link) => link,
            Err(error) => {
                failed(0, "prepare-session-bus", &error);
                return;
            }
        };
        link.on_event(|app, event| match event {
            ServiceEvent::Message(Some(event)) => app.0.network_event(event),
            ServiceEvent::Disconnected(reason)
                if app.0.network.accepts_mount(app.0.network.token) =>
            {
                stilra_log::warn!(
                    "network",
                    request = app.0.network.token,
                    error_kind = reason,
                    "session bus disconnected during GVfs request"
                );
                app.0
                    .network_failed(app.0.network.token, disconnect_message(reason).into());
            }
            ServiceEvent::Reconnected => {
                stilra_log::info!("network", "session bus reconnected");
            }
            _ => {}
        });
        self.0.network.service = Some(link);
    }

    pub(in crate::app) fn register_owner_watch(
        &mut self,
        runtime: &mut Runtime<'static, Self>,
    ) -> io::Result<()> {
        let handle = runtime.attach(OwnerWatch::default(), |app, ()| {
            app.0.owner_view_changed();
            Ok(())
        })?;
        self.0.network.owners = Some(handle);
        Ok(())
    }
}
