use super::{group, pad_v2, tablet, *};

pub(super) struct Pad {
    pub object: pad_v2::ZwpTabletPadV2,
    group: group::ZwpTabletPadGroupV2,
    rings: [Option<ring::ZwpTabletPadRingV2>; 2],
    strips: [Option<strip::ZwpTabletPadStripV2>; 2],
    active: [bool; 4],
    focus: Option<(tablet::ZwpTabletV2, wl_surface::WlSurface)>,
}

impl Pad {
    pub fn announce(
        seat: &seat::ZwpTabletSeatV2,
        client: &Client,
        display: &DisplayHandle,
        axes: PadAxes,
    ) -> Option<Self> {
        let version = seat.version();
        let object = client
            .create_resource::<pad_v2::ZwpTabletPadV2, _, State>(display, version, Data(()))
            .ok()?;
        let group = client
            .create_resource::<group::ZwpTabletPadGroupV2, _, State>(display, version, Data(()))
            .ok()?;
        let rings = [0, 1].map(|index| {
            axes.axes[index].and_then(|_| {
                client
                    .create_resource::<ring::ZwpTabletPadRingV2, _, State>(
                        display,
                        version,
                        Data(()),
                    )
                    .ok()
            })
        });
        let strips = [2, 3].map(|index| {
            axes.axes[index].and_then(|_| {
                client
                    .create_resource::<strip::ZwpTabletPadStripV2, _, State>(
                        display,
                        version,
                        Data(()),
                    )
                    .ok()
            })
        });
        let buttons = axes.buttons.count_ones();
        seat.pad_added(&object);
        object.buttons(buttons);
        object.group(&group);
        group.buttons((0..buttons).flat_map(u32::to_ne_bytes).collect());

        for ring in rings.iter().flatten() {
            group.ring(ring);
        }

        for strip in strips.iter().flatten() {
            group.strip(strip);
        }

        group.modes(1);
        group.done();
        object.done();

        Some(Self {
            object,
            group,
            focus: None,
            rings,
            strips,
            active: [false; 4],
        })
    }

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
