use super::*;
use stilra_wlclient::Size;

impl OutputHandler for State {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    fn output_changed(&mut self, _: u32) {
        self.changed = true;
    }

    fn output_removed(&mut self, id: u32) {
        if self.placement.is_some_and(|(output, ..)| output == id) {
            self.hide();
        }

        self.changed = true;
    }
}

impl LayerHandler for State {
    type Key = u32;
    fn layer_configure(&mut self, _: u32, size: Size) {
        if let Some(view) = &mut self.view {
            view.configure(size);
        }
    }

    fn layer_closed(&mut self, _: u32) {
        self.hide();
    }
}

impl ScaleHandler for State {
    type Key = u32;
    fn scale_changed(&mut self, _: u32, _: Scale) {
        self.changed = true;
        self.repaint();
    }
}

impl Dispatch<WmPanelV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WmPanelV1,
        event: wm_panel_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        stilra_app::profiling::wire_milestone("notification-event", || {
            [
                u64::from(matches!(event, wm_panel_v1::Event::NotificationHold { .. })),
                0,
                0,
                0,
            ]
        });
        if let wm_panel_v1::Event::FocusedOutput { name } = &event {
            state.focused_output.clone_from(name);
        }

        if let wm_panel_v1::Event::NotificationHold { held } = event {
            state.privacy = held != 0;
            if state.privacy {
                state.reply.close();
                state.focus.set(None);
                state
                    .commands
                    .retain(|command| !matches!(command, Command::Reply(..)));
            }
            state.changed = true;
        }
    }
}
