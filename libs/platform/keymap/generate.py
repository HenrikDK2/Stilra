#!/usr/bin/env python3
"""Regenerate the stilra-keymap keysym table and test fixtures from libxkbcommon.

Offline tool, never run by tests or builds. Needs libxkbcommon (with its
development header) and xkeyboard-config, both in the dev shell:

    nix develop -c python3 libs/platform/keymap/generate.py <libxkbcommon.so> <xkbcommon-keysyms.h>

Writes:
- src/keysyms.txt: every keysym name with its value and, when the rule in
  src/keysym.rs cannot derive it, the Unicode code point libxkbcommon reports.
- tests/fixtures/<layout>.xkb: the v1 text keymap a compositor sends.
- tests/fixtures/<layout>.expected: keysym and character per key and
  modifier state, as reported by xkb_state.
"""

import ctypes
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
FIXTURES = HERE / "tests" / "fixtures"

# fixture name -> (layout, variant, options)
LAYOUTS = {
    "us": ("us", "", ""),
    "us-intl": ("us", "intl", ""),
    "de": ("de", "", ""),
    "no": ("no", "", ""),
    "dk": ("dk", "", ""),
    "us-de": ("us,de", "", ""),
    "de-caps-level3": ("de", "", "lv3:caps_switch_capslock_with_ctrl"),
    "de-neo": ("de", "neo", ""),
    "az": ("az", "", ""),
    "gr": ("gr", "", ""),
}

SHIFT = 0x01
LOCK = 0x02
CONTROL = 0x04
NUM_LOCK = 0x10
LEVEL_THREE = 0x80

# (name, depressed, latched, locked, group)
STATES = [
    ("base", 0, 0, 0, 0),
    ("shift", SHIFT, 0, 0, 0),
    ("latched-shift", 0, SHIFT, 0, 0),
    ("caps", 0, 0, LOCK, 0),
    ("shift-caps", SHIFT, 0, LOCK, 0),
    ("level3", LEVEL_THREE, 0, 0, 0),
    ("shift-level3", SHIFT | LEVEL_THREE, 0, 0, 0),
    ("caps-level3", LEVEL_THREE, 0, LOCK, 0),
    ("num", 0, 0, NUM_LOCK, 0),
    ("shift-num", SHIFT, 0, NUM_LOCK, 0),
    ("control", CONTROL, 0, 0, 0),
    ("group2", 0, 0, 0, 1),
    ("shift-group2", SHIFT, 0, 0, 1),
    ("level3-group2", LEVEL_THREE, 0, 0, 1),
]

EVDEV_OFFSET = 8
MAX_EVDEV = 255
KEYMAP_FORMAT_TEXT_V1 = 1


class RuleNames(ctypes.Structure):
    _fields_ = [
        ("rules", ctypes.c_char_p),
        ("model", ctypes.c_char_p),
        ("layout", ctypes.c_char_p),
        ("variant", ctypes.c_char_p),
        ("options", ctypes.c_char_p),
    ]


def load(library_path):
    xkb = ctypes.CDLL(library_path)
    xkb.xkb_context_new.restype = ctypes.c_void_p
    xkb.xkb_keymap_new_from_names.restype = ctypes.c_void_p
    xkb.xkb_keymap_new_from_names.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(RuleNames),
        ctypes.c_int,
    ]
    xkb.xkb_keymap_get_as_string.restype = ctypes.c_void_p
    xkb.xkb_keymap_get_as_string.argtypes = [ctypes.c_void_p, ctypes.c_int]
    xkb.xkb_keymap_key_repeats.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    xkb.xkb_state_new.restype = ctypes.c_void_p
    xkb.xkb_state_new.argtypes = [ctypes.c_void_p]
    xkb.xkb_state_unref.argtypes = [ctypes.c_void_p]
    xkb.xkb_state_update_mask.argtypes = [ctypes.c_void_p] + [ctypes.c_uint32] * 6
    xkb.xkb_state_key_get_one_sym.restype = ctypes.c_uint32
    xkb.xkb_state_key_get_one_sym.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    xkb.xkb_state_key_get_utf32.restype = ctypes.c_uint32
    xkb.xkb_state_key_get_utf32.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
    xkb.xkb_keysym_to_utf32.restype = ctypes.c_uint32
    xkb.xkb_keysym_to_utf32.argtypes = [ctypes.c_uint32]

    return xkb


def derived_unicode(value):
    """Mirror keysym_to_char's rule in src/keysym.rs for values it covers."""
    if 0x20 <= value <= 0x7E or 0xA0 <= value <= 0xFF:
        return value

    if 0x01000000 <= value <= 0x0110FFFF:
        return value - 0x01000000

    return None


def write_keysyms(xkb, header_path):
    pattern = re.compile(r"^#define XKB_KEY_(\w+)\s+(0x[0-9a-fA-F]+)", re.MULTILINE)
    lines = []

    for name, value_text in pattern.findall(pathlib.Path(header_path).read_text()):
        value = int(value_text, 16)
        unicode = xkb.xkb_keysym_to_utf32(value)

        if unicode == 0 or unicode == derived_unicode(value):
            lines.append(f"{name} {value:x}")
        else:
            lines.append(f"{name} {value:x} {unicode:x}")

    lines.sort(key=lambda line: line.split()[0])
    (HERE / "src" / "keysyms.txt").write_text("\n".join(lines) + "\n")


def compile_keymap(xkb, context, layout, variant, options):
    names = RuleNames(b"evdev", b"pc105", layout.encode(), variant.encode(), options.encode())
    keymap = xkb.xkb_keymap_new_from_names(context, ctypes.byref(names), 0)

    if not keymap:
        sys.exit(f"cannot compile layout {layout}")

    text = ctypes.string_at(xkb.xkb_keymap_get_as_string(keymap, KEYMAP_FORMAT_TEXT_V1))

    return keymap, text.decode()


def expected_lines(xkb, keymap):
    state = xkb.xkb_state_new(keymap)
    lines = []

    for evdev in range(1, MAX_EVDEV + 1):
        keycode = evdev + EVDEV_OFFSET

        if not xkb.xkb_keymap_key_repeats(keymap, keycode):
            lines.append(f"{evdev} no-repeat")

        for name, depressed, latched, locked, group in STATES:
            xkb.xkb_state_update_mask(state, depressed, latched, locked, 0, 0, group)
            sym = xkb.xkb_state_key_get_one_sym(state, keycode)

            if sym == 0:
                continue

            # Control turns letters into C0 codes in xkb_state; the crate
            # leaves that to callers, so compare the plain keysym character.
            if depressed & CONTROL:
                unicode = xkb.xkb_keysym_to_utf32(sym)
            else:
                unicode = xkb.xkb_state_key_get_utf32(state, keycode)

            lines.append(f"{evdev} {name} {sym:x} {unicode:x}")

    xkb.xkb_state_unref(state)

    return lines


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)

    xkb = load(sys.argv[1])
    write_keysyms(xkb, sys.argv[2])
    context = xkb.xkb_context_new(0)
    FIXTURES.mkdir(parents=True, exist_ok=True)

    for fixture, (layout, variant, options) in LAYOUTS.items():
        keymap, text = compile_keymap(xkb, context, layout, variant, options)
        location = HERE / "src" if fixture == "us-de" else FIXTURES
        (location / f"{fixture}.xkb").write_text(text)
        expected = expected_lines(xkb, keymap)
        (FIXTURES / f"{fixture}.expected").write_text("\n".join(expected) + "\n")


if __name__ == "__main__":
    main()
