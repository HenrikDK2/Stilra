use super::*;
use wayland_client::{EventQueue, globals::GlobalList};
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};
use wayland_protocols::wp::tearing_control::v1::client::{
    wp_tearing_control_manager_v1::WpTearingControlManagerV1,
    wp_tearing_control_v1::{PresentationHint, WpTearingControlV1},
};

use wayland_protocols::wp::{
    commit_timing::v1::client::{
        wp_commit_timer_v1::WpCommitTimerV1, wp_commit_timing_manager_v1::WpCommitTimingManagerV1,
    },
    fifo::v1::client::{wp_fifo_manager_v1::WpFifoManagerV1, wp_fifo_v1::WpFifoV1},
};

use wp_presentation_feedback::{Event, Kind};

delegate_noop!(Client: ignore WpTearingControlManagerV1);
delegate_noop!(Client: ignore WpTearingControlV1);
delegate_noop!(Client: ignore WpFifoManagerV1);
delegate_noop!(Client: ignore WpFifoV1);
delegate_noop!(Client: ignore WpCommitTimingManagerV1);
delegate_noop!(Client: ignore WpCommitTimerV1);

pub(super) fn set_hint(
    globals: &GlobalList,
    surface: &wl_surface::WlSurface,
    queue: &QueueHandle<Client>,
    hint: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let manager = globals.bind::<WpTearingControlManagerV1, _, _>(queue, 1..=1, ())?;
    let control = manager.get_tearing_control(surface, queue, ());
    manager.destroy();
    control.set_presentation_hint(if hint == "async" {
        PresentationHint::Async
    } else {
        PresentationHint::Vsync
    });

    Ok(())
}

impl Dispatch<wp_presentation::WpPresentation, ()> for Client {
    fn event(
        _: &mut Self,
        _: &wp_presentation::WpPresentation,
        event: wp_presentation::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_presentation::Event::ClockId { clk_id } = event {
            assert_eq!(clk_id, 1);
            eprintln!("clock {clk_id}");
        }
    }
}

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, u8> for Client {
    fn event(
        client: &mut Self,
        _: &wp_presentation_feedback::WpPresentationFeedback,
        event: Event,
        tag: &u8,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            Event::SyncOutput { .. } => eprintln!("sync {tag}"),
            Event::Presented {
                tv_sec_hi,
                tv_sec_lo,
                tv_nsec,
                refresh,
                seq_hi,
                seq_lo,
                flags,
            } => {
                let sec = (u64::from(tv_sec_hi) << 32) | u64::from(tv_sec_lo);
                let seq = (u64::from(seq_hi) << 32) | u64::from(seq_lo);
                assert!(tv_nsec < 1_000_000_000);

                let expected_flags = if *tag == 3 {
                    Kind::ZeroCopy
                } else {
                    Kind::empty()
                };

                if std::env::args().nth(3).as_deref() == Some("kms") {
                    let wayland_client::WEnum::Value(flags) = flags else {
                        panic!("unknown presentation flags");
                    };

                    assert!(flags.contains(Kind::Vsync));
                    assert_eq!(
                        flags.contains(Kind::HwClock),
                        flags.contains(Kind::HwCompletion)
                    );
                } else {
                    assert_eq!(flags, wayland_client::WEnum::Value(expected_flags));
                }

                client.presentation_tag = *tag;
                eprintln!(
                    "presented {tag} {} {refresh} {seq}",
                    sec * 1_000_000_000 + u64::from(tv_nsec)
                );
            }
            Event::Discarded => eprintln!("discarded {tag}"),
            _ => {}
        }
    }
}

fn timed(
    globals: &GlobalList,
    queue: &mut EventQueue<Client>,
    client: &mut Client,
    manager: &wp_presentation::WpPresentation,
    tree: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = queue.handle();

    let child = if tree {
        let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(&q, 1..=4, ())?;
        let subcompositor =
            globals.bind::<wl_subcompositor::WlSubcompositor, _, _>(&q, 1..=1, ())?;
        let child = compositor.create_surface(&q, ());
        let sub = subcompositor.get_subsurface(&child, &client.surface, &q, ());
        let (buffer, _) =
            harness::solid_buffer(globals, &q, 20, 20, wl_shm::Format::Xrgb8888, 0x00e0_e0e0)?;
        sub.set_position(20, 20);
        child.attach(Some(&buffer), 0, 0);
        child.damage(0, 0, 20, 20);
        Some(child)
    } else {
        None
    };
    let timer = globals.bind::<WpCommitTimingManagerV1, _, _>(&q, 1..=1, ())?;
    let timer = timer.get_timer(child.as_ref().unwrap_or(&client.surface), &q, ());
    let deadline = stilra_sys::time::monotonic_ns() + 40_000_000;
    let sec = deadline / 1_000_000_000;
    timer.set_timestamp(
        (sec >> 32) as u32,
        sec as u32,
        (deadline % 1_000_000_000) as u32,
    );
    eprintln!("deadline {deadline}");

    if let Some(child) = &child {
        manager.feedback(child, &q, 2);
        child.commit();
    }

    manager.feedback(&client.surface, &q, 1);
    client.surface.commit();
    timer.destroy();

    let last = if child.is_some() { 2 } else { 1 };

    while client.presentation_tag != last {
        queue.blocking_dispatch(client)?;
    }

    if let Some(child) = child {
        let fifo = globals.bind::<WpFifoManagerV1, _, _>(&q, 1..=1, ())?;
        let fifo = fifo.get_fifo(&child, &q, ());
        fifo.set_barrier();
        manager.feedback(&child, &q, 4);
        child.commit();
        client.surface.commit();

        fifo.wait_barrier();
        manager.feedback(&child, &q, 5);
        child.commit();
        client.surface.commit();

        while client.presentation_tag != 5 {
            queue.blocking_dispatch(client)?;
        }
    }

    Ok(())
}

pub(super) fn run(
    globals: &GlobalList,
    queue: &mut EventQueue<Client>,
    s: &mut Client,
    (_, xdg, top): (
        xdg_wm_base::XdgWmBase,
        xdg_surface::XdgSurface,
        xdg_toplevel::XdgToplevel,
    ),
) -> Result<(), Box<dyn std::error::Error>> {
    let q = queue.handle();
    let manager = globals.bind::<wp_presentation::WpPresentation, _, _>(&q, 2..=2, ())?;
    let _output = globals.bind::<wl_output::WlOutput, _, _>(&q, 1..=4, ())?;
    // Ack the initial configure and map the surface before requesting feedback.
    queue.roundtrip(s)?;
    queue.roundtrip(s)?;

    let request = |surface: &wl_surface::WlSurface, tag| manager.feedback(surface, &q, tag);

    let mode = std::env::args().nth(3);

    if mode.as_deref() == Some("fifo") {
        let fifo_manager = globals.bind::<WpFifoManagerV1, _, _>(&q, 1..=1, ())?;
        let fifo = fifo_manager.get_fifo(&s.surface, &q, ());
        fifo.set_barrier();
        request(&s.surface, 1);
        s.surface.commit();
        fifo.wait_barrier();
        request(&s.surface, 2);
        s.surface.commit();
        fifo.destroy();

        while s.presentation_tag != 2 {
            queue.blocking_dispatch(s)?;
        }

        let replacement = fifo_manager.get_fifo(&s.surface, &q, ());
        queue.roundtrip(s)?;
        replacement.destroy();
        queue.roundtrip(s)?;

        return Ok(());
    }

    if matches!(mode.as_deref(), Some("timed" | "timed-tree")) {
        return timed(
            globals,
            queue,
            s,
            &manager,
            mode.as_deref() == Some("timed-tree"),
        );
    }

    if mode.as_deref() == Some("disconnect") {
        request(&s.surface, 9);
        queue.roundtrip(s)?;
        return Ok(());
    }

    // Use feedback alone to drive ticks and wait for each commit to present.
    for tags in [&[1, 2][..], &[3][..]] {
        if tags == [3] {
            top.set_fullscreen(None);
            queue.roundtrip(s)?;
            queue.roundtrip(s)?;
        }

        for tag in tags {
            request(&s.surface, *tag);
        }

        s.surface.commit();

        while s.presentation_tag != *tags.last().unwrap() {
            queue.blocking_dispatch(s)?;
        }
    }

    top.unset_fullscreen();
    queue.roundtrip(s)?;
    queue.roundtrip(s)?;
    request(&s.surface, 4);
    s.surface.commit();
    request(&s.surface, 5);
    s.surface.commit();

    while s.presentation_tag != 5 {
        queue.blocking_dispatch(s)?;
    }

    request(&s.surface, 6);
    s.surface.commit();
    top.destroy();
    xdg.destroy();
    s.surface.destroy();
    queue.roundtrip(s)?;

    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(&q, 1..=4, ())?;
    let hidden = compositor.create_surface(&q, ());
    request(&hidden, 7);
    hidden.commit();
    // Discard while the hidden surface is alive.
    queue.roundtrip(s)?;
    queue.roundtrip(s)?;
    hidden.destroy();
    Ok(())
}
