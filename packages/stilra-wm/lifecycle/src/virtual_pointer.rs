use crate::Data;
use crate::prelude::*;
use wayland_protocols_wlr::virtual_pointer::v1::server::*;
use wm_capture_ops::policy::access;
use wm_compose::pointer_follow::PointerFollowState as _;
use wm_input_base::input::pointer::PointerEventStateApi as _;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_input_base::input::pointer::space::PointerSpaceState as _;
use wm_input_ops::pointer::motion::PointerMotionState as _;
use wm_input_ops::virtual_input::VirtualInputState as _;
global_impl!(
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    |_s, _obj| {},
    visible = access::virtual_input
);
requests!(
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    Data<()>,
    |_s, _o, req, _ud, init| {
        if let zwlr_virtual_pointer_manager_v1::Request::CreateVirtualPointer { id, .. } = req {
            init.init(id, Data(()));
        }
    }
);
requests!(
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    Data<()>,
    |s, pointer, req, _ud, _init| {
        use zwlr_virtual_pointer_v1::Request::*;
        if !access::can_inject(s, pointer) {
            s.refresh_virtual_input(wm_input_ops::ownership::Refresh::Policy);
            return;
        }
        s.serial = s.serial.wrapping_add(1);

        // Axis, button, and frame events follow the motion and hover-focus coalescing holds back.
        if !matches!(req, MotionAbsolute { .. } | Motion { .. }) {
            s.flush_hover_focus();
            s.flush_motion();
        }

        match req {
            MotionAbsolute {
                time,
                x,
                y,
                x_extent,
                y_extent,
            } if x_extent > 0 && y_extent > 0 => {
                // The extent spans every output in the logical space.
                let bounds = s.logical_bounds();
                let logical_x =
                    f64::from(bounds.x) + f64::from(x) * f64::from(bounds.w) / f64::from(x_extent);
                let logical_y =
                    f64::from(bounds.y) + f64::from(y) * f64::from(bounds.h) / f64::from(y_extent);
                let (x, y) = s.logical_to_canvas((logical_x, logical_y));
                s.motion(time, x, y)
            }
            Motion { time, dx, dy } => {
                let (x, y) = s.pointer_moved_by((dx, dy));
                s.motion(time, x, y)
            }
            Button {
                time,
                button,
                state: WEnum::Value(value),
            } => s.virtual_button(pointer, time, button, value),
            Axis {
                time,
                axis: WEnum::Value(axis),
                value,
            } => {
                for p in s.pointer_targets() {
                    p.axis(time, axis, value)
                }
            }
            AxisSource {
                axis_source: WEnum::Value(source),
            } => {
                for p in s.pointer_targets().filter(|p| p.version() >= 5) {
                    p.axis_source(source)
                }
            }
            AxisStop {
                time,
                axis: WEnum::Value(axis),
            } => {
                for p in s.pointer_targets().filter(|p| p.version() >= 5) {
                    p.axis_stop(time, axis)
                }
            }
            AxisDiscrete {
                time,
                axis: WEnum::Value(axis),
                value,
                discrete,
            } => {
                for p in s.pointer_targets() {
                    // Continuous motion remains valid when there are no wheel steps.
                    if discrete != 0 {
                        if p.version() >= 8 {
                            p.axis_value120(axis, discrete.saturating_mul(120));
                        } else if p.version() >= 5 {
                            p.axis_discrete(axis, discrete);
                        }
                    }
                    p.axis(time, axis, value);
                }
            }
            Frame => {
                for p in s.pointer_targets() {
                    if p.version() >= 5 {
                        p.frame()
                    }
                }
            }
            _ => {}
        }
    }
);
pub fn register(display: &DisplayHandle) {
    display
        .create_global::<State, zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, _>(
            1,
            Data(()),
        );
}
