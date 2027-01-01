use stilra_input::tablet::PadMotion;
use wayland_protocols::wp::tablet::zv2::server::{
    zwp_tablet_pad_group_v2 as group, zwp_tablet_pad_ring_v2 as ring,
    zwp_tablet_pad_strip_v2 as strip, zwp_tablet_pad_v2 as pad_v2, zwp_tablet_v2 as tablet,
};
use wayland_server::{Resource, protocol::wl_surface};

pub struct Pad {
    pub object: pad_v2::ZwpTabletPadV2,
    group: group::ZwpTabletPadGroupV2,
    rings: [Option<ring::ZwpTabletPadRingV2>; 2],
    strips: [Option<strip::ZwpTabletPadStripV2>; 2],
    active: [bool; 4],
    focus: Option<(tablet::ZwpTabletV2, wl_surface::WlSurface)>,
}

impl Pad {
    /// The pad just announced as `object`, with its one group and that group's axes.
    #[inline]
    pub fn new(
        object: pad_v2::ZwpTabletPadV2,
        group: group::ZwpTabletPadGroupV2,
        rings: [Option<ring::ZwpTabletPadRingV2>; 2],
        strips: [Option<strip::ZwpTabletPadStripV2>; 2],
    ) -> Self {
        Self {
            object,
            group,
            focus: None,
            rings,
            strips,
            active: [false; 4],
        }
    }

    #[inline]
    pub fn focus(
        &mut self,
        serial: u32,
        time: u32,
        tablet: &tablet::ZwpTabletV2,
        surface: Option<&wl_surface::WlSurface>,
    ) {
        if self
            .focus
            .as_ref()
            .is_some_and(|(old_tablet, old_surface)| {
                old_tablet == tablet && Some(old_surface) == surface
            })
        {
            return;
        }

        self.leave(serial, time);

        if let Some(surface) = surface {
            self.object.enter(serial, tablet, surface);
            self.group.mode_switch(time, serial, 0);
            self.focus = Some((tablet.clone(), surface.clone()));
        }
    }

    #[inline]
    pub fn leave(&mut self, serial: u32, time: u32) {
        self.motion(time, PadMotion::Ring(0, None));
        self.motion(time, PadMotion::Ring(1, None));
        self.motion(time, PadMotion::Strip(0, None));
        self.motion(time, PadMotion::Strip(1, None));
        self.active = [false; 4];

        if let Some((_, surface)) = self.focus.take()
            && surface.is_alive()
        {
            self.object.leave(serial, &surface);
        }
    }

    #[inline]
    pub fn motion(&mut self, time: u32, motion: PadMotion) {
        if !self
            .focus
            .as_ref()
            .is_some_and(|(_, surface)| surface.is_alive())
        {
            return;
        }

        match motion {
            PadMotion::Ring(index, position) => {
                let Some(ring) = self
                    .rings
                    .get(index)
                    .and_then(Option::as_ref)
                    .filter(|ring| ring.is_alive())
                else {
                    return;
                };

                if let Some(angle) = position {
                    ring.source(ring::Source::Finger);
                    ring.angle(angle);
                } else if self.active[index] {
                    ring.stop();
                } else {
                    return;
                }

                self.active[index] = position.is_some();
                ring.frame(time);
            }
            PadMotion::Strip(index, position) => {
                let Some(strip) = self
                    .strips
                    .get(index)
                    .and_then(Option::as_ref)
                    .filter(|strip| strip.is_alive())
                else {
                    return;
                };

                if let Some(position) = position {
                    strip.source(strip::Source::Finger);
                    strip.position(position);
                } else if self.active[index + 2] {
                    strip.stop();
                } else {
                    return;
                }

                self.active[index + 2] = position.is_some();
                strip.frame(time);
            }
        }
    }

    #[inline]
    pub fn button(&self, time: u32, button: u32, down: bool) {
        if !self
            .focus
            .as_ref()
            .is_some_and(|(_, surface)| surface.is_alive())
        {
            return;
        }

        let state = if down {
            pad_v2::ButtonState::Pressed
        } else {
            pad_v2::ButtonState::Released
        };
        self.object.button(time, button, state);
    }
}
