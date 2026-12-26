//! Mapping, compositor presentation and physical luminance are distinct.
use super::*;
use wayland_protocols::wp::presentation_time::client::{
    wp_presentation::WpPresentation, wp_presentation_feedback as feedback,
};

noop_core!(Client: WpPresentation);

impl Dispatch<described::WpImageDescriptionV1, ()> for Client {
    fn event(
        state: &mut Self,
        _: &described::WpImageDescriptionV1,
        event: described::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.description = Some(match event {
            described::Event::Ready { .. } => Ok(()),
            other => Err(format!("HDR description unavailable: {other:?}").into()),
        });
    }
}

impl Dispatch<feedback::WpPresentationFeedback, ()> for Client {
    fn event(
        _: &mut Self,
        _: &feedback::WpPresentationFeedback,
        event: feedback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            feedback::Event::Presented { .. } => {
                eprintln!("hdr first_commit=presented luminance=unmeasured")
            }
            feedback::Event::Discarded => {
                eprintln!("hdr first_commit=discarded luminance=unmeasured")
            }
            _ => {}
        }
    }
}

pub(super) fn tag(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Client>,
    client: &mut Client,
    surface: &wl_surface::WlSurface,
) -> Result<()> {
    let q = &queue.handle();
    let colors: WpColorManagerV1 = globals.bind(q, 1..=1, ())?;
    let request = colors.create_parametric_creator(q, ());
    request.set_tf_named(manager::TransferFunction::St2084Pq);
    request.set_primaries_named(manager::Primaries::Bt2020);
    let description = request.create(q, ());

    while client.description.is_none() {
        queue.blocking_dispatch(client)?;
    }

    client.description.take().expect("description replied")?;
    colors
        .get_surface(surface, q, ())
        .set_image_description(&description, manager::RenderIntent::Perceptual);

    match globals.bind::<WpPresentation, _, _>(q, 1..=1, ()) {
        Ok(presentation) => {
            presentation.feedback(surface, q, ());
        }
        Err(error) => eprintln!("hdr first_commit=unknown luminance=unmeasured ({error})"),
    }

    Ok(())
}
