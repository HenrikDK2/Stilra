"""Registry of the panel process flows (rail, services, drawer, icons, layout, companions)."""

import nested_panel_flow
import panel_layout_flow
import panel_dashboard_flow
import panel_devices_flow
import panel_header_flow
import panel_menu_flow
import panel_rail_flow
import panel_toggle_flow
from companion_flow import default_companions, panel_config
from panel_app_flow import (
    panel_arrangement,
    panel_notification_pixels,
    panel_rail,
    panel_service_pixels,
)
from panel_drawer_flow import (
    panel_calendar_pixels,
    panel_drawer_pixels,
    panel_drawer_tiles,
    panel_outside_click,
)
from panel_icons_flow import panel_dashboard_app_icon, panel_icons


def named_flows():
    """Flow name -> flow, for `session-smoke`."""
    flows = {
        f.__name__.replace("_", "-"): f
        for f in (
            panel_rail,
            panel_service_pixels,
            panel_notification_pixels,
            panel_drawer_pixels,
            panel_calendar_pixels,
            panel_drawer_tiles,
            panel_outside_click,
            panel_arrangement,
            panel_icons,
            panel_dashboard_app_icon,
            default_companions,
            panel_config,
        )
    }

    for flow in (
        panel_toggle_flow.panel_right_click_network,
        panel_toggle_flow.panel_right_click_vpn,
        panel_toggle_flow.panel_right_click_bluetooth,
        panel_toggle_flow.panel_right_click_dnd,
        panel_toggle_flow.panel_scroll_brightness,
        panel_toggle_flow.panel_right_click_mute,
        panel_dashboard_flow.panel_sound_card,
        panel_devices_flow.panel_sound_inputs,
        panel_devices_flow.panel_slider_keys,
        panel_devices_flow.panel_bluetooth_confirm,
        panel_devices_flow.panel_bluetooth_pin,
        panel_devices_flow.panel_bluetooth_devices,
        panel_dashboard_flow.panel_dashboard_shot,
        panel_header_flow.panel_dashboard_actions,
        panel_header_flow.panel_dashboard_without_power,
        panel_dashboard_flow.panel_wifi_connect_open,
        panel_dashboard_flow.panel_wifi_password,
        panel_dashboard_flow.panel_clear_all,
        panel_dashboard_flow.panel_notification_reply,
        panel_dashboard_flow.panel_detail_shot,
        panel_dashboard_flow.panel_dashboard_media,
        panel_dashboard_flow.panel_media_title_pages,
        panel_dashboard_flow.panel_dashboard_tiles,
        panel_dashboard_flow.panel_ethernet_collapse,
        panel_dashboard_flow.panel_dashboard_slider,
        panel_dashboard_flow.panel_dashboard_color,
    ):
        flows[flow.__name__.replace("_", "-")] = flow

    flows["panel-rail-clicks"] = panel_rail_flow.panel_rail_clicks
    flows["panel-rail-geometry"] = panel_rail_flow.panel_rail_geometry
    flows["panel-rail-layout"] = panel_rail_flow.panel_rail_layout
    flows["panel-rail-menu"] = panel_menu_flow.panel_rail_menu
    flows["panel-rail-menu-dismiss"] = panel_menu_flow.panel_rail_menu_dismiss
    flows["panel-rail-tooltip"] = panel_menu_flow.panel_rail_tooltip
    flows["panel-rail-wheel"] = panel_menu_flow.panel_rail_wheel
    flows["panel-rail-installed"] = panel_menu_flow.panel_rail_installed
    flows["panel-rail-default-files"] = panel_menu_flow.panel_rail_default_files
    flows["panel-rail-urgent"] = panel_menu_flow.panel_rail_urgent
    flows["panel-rail-x11-urgent"] = panel_menu_flow.panel_rail_x11_urgent
    flows["panel-rail-window-wheel"] = panel_menu_flow.panel_rail_window_wheel
    flows["nested-in-headless"] = nested_panel_flow.nested_panel
    flows["nested-host-scale-150"] = lambda: nested_panel_flow.scaled_panel(1.5)
    flows["nested-host-scale-200"] = lambda: nested_panel_flow.scaled_panel(2)
    flows["nested-host-scale-integer"] = lambda: nested_panel_flow.scaled_panel(2, True)
    flows["panel-layout-800x600"] = panel_layout_flow.small
    flows["panel-layout-1920x1080"] = panel_layout_flow.large

    return flows
