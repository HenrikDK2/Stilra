"""Fakes for the osd flows: a Pulse server with a microphone, and a logind on a private bus."""


from picker_flow import FONT_CONFIG as PANEL_FONT_CONFIG

SET_SINK_VOLUME = 36
LOGIND = "org.freedesktop.login1"

# The shared font settings, with the panel off: it would take the fake Pulse connection.
FONT_CONFIG = "panel = off\n" + PANEL_FONT_CONFIG

__all__ = ["FONT_CONFIG", "connected", "endpoint", "bus"]
