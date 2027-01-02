//! `zwp_linux_dmabuf_v1`: formats, feedback objects and buffer creation. Commits are applied in
//! `commit/dmabuf.rs`.
use crate::user_data::Data;
use std::io;
use wayland_protocols::wp::linux_dmabuf::zv1::server::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_feedback_v1 as feedback,
    zwp_linux_dmabuf_v1 as manager,
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};
use wm_buffer::dmabuf::{Account, FORMATS, Image};
use wm_commit_dmabuf::scanout::DmabufScanoutStateOps as _;
use wm_commit_model::feedback::{Feedback, Shared};
use wm_state::State;

mod parameters;

pub fn register(display: &DisplayHandle) -> io::Result<()> {
    let data = Feedback::with_formats(FORMATS.to_vec())?;
    display
        .create_global::<State, manager::ZwpLinuxDmabufV1, _>(4, Data(std::sync::Arc::new(data)));

    Ok(())
}

impl GlobalDispatch<manager::ZwpLinuxDmabufV1, Data<Shared>> for State {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        client: &Client,
        new: New<manager::ZwpLinuxDmabufV1>,
        data: &Data<Shared>,
        init: &mut DataInit<'_, Self>,
    ) {
        state
            .render
            .copier
            .linear
            .get_or_insert_with(|| data.0.clone());
        let mut accounts = data
            .accounts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        accounts.retain(|_, a| a.strong_count() > 0);
        let entry = accounts.entry(client.id()).or_default();
        let account = entry.upgrade().unwrap_or_default();
        *entry = std::sync::Arc::downgrade(&account);
        let obj = init.init(new, Data((data.0.clone(), account)));

        for &(format, modifier, _) in FORMATS {
            let fmt = u32::from_le_bytes(format);

            match obj.version() {
                1 | 2 => obj.format(fmt),
                3 => obj.modifier(fmt, (modifier >> 32) as u32, modifier as u32),
                _ => {}
            }
        }
    }
}

requests!(
    manager::ZwpLinuxDmabufV1,
    Data<(Shared, Account)>,
    |s, manager, req, data, init| {
        match req {
            manager::Request::CreateParams { params_id } => {
                s.render
                    .copier
                    .prepare(wm_commit_intake::sampled::device(&s.render.gpu));
                init.init(params_id, parameters::Planes::new(data.0.1.clone()));
            }
            manager::Request::GetDefaultFeedback { id } => {
                let obj = init.init(id, Data(()));
                if !s.can_add_dmabuf_feedback(&obj) {
                    manager.post_error(0u32, "too many dmabuf feedback objects");
                    return;
                }
                // Mesa allocates its EGL swapchain from the initial feedback.
                s.render
                    .copier
                    .prepare(wm_commit_intake::sampled::device(&s.render.gpu));
                s.render.copier.initial_feedback(obj.clone(), &data.0.0);
                s.render.copier.listeners.push(obj);
            }
            manager::Request::GetSurfaceFeedback { id, surface } => {
                let obj = init.init(id, Data(()));
                if !s.can_add_dmabuf_feedback(&obj) {
                    manager.post_error(0u32, "too many dmabuf feedback objects");
                    return;
                }
                s.render
                    .copier
                    .prepare(wm_commit_intake::sampled::device(&s.render.gpu));
                s.render.copier.initial_feedback(obj.clone(), &data.0.0);
                s.watch_surface_feedback(obj, surface);
            }
            _ => {}
        }
    }
);

impl Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, Data<()>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        _: feedback::Request,
        _: &Data<()>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &feedback::ZwpLinuxDmabufFeedbackV1,
        _: &Data<()>,
    ) {
        state.render.copier.listeners.retain(|item| item != obj);
        state
            .render
            .copier
            .watches
            .retain(|watch| &watch.obj != obj);
    }
}
