"""Check POINTER_FOCUS=wire stderr offline. Report only phase names and counts."""

import argparse
import json
import re
from pathlib import Path

PHASES = ("firefox", "cross", "foot", "reverse")
MOTION = re.compile(rb"<- zwlr_virtual_pointer_v1@\d+\.motion_absolute,?\s*\(")
BUTTON = re.compile(rb"<- zwlr_virtual_pointer_v1@\d+\.button,?\s*\(")
ENTER = re.compile(
    rb"-> wl_keyboard@\d+\.enter\((\d+),\s*wl_surface@(\d+(?:\[\d+\])?)\s*,"
)


def validate(lines):
    results = {}
    order = PHASES
    phase = None
    crossing = None
    moves = 0
    enters = {}
    for raw in lines:
        if raw.startswith(b"BEGIN "):
            name = raw[6:].strip()
            # Earlier captures marked the idle interval as well.
            if not results and name == b"idle":
                order = ("idle",) + PHASES
            index = len(results)
            if phase or index >= len(order) or order[index].encode() != name:
                raise ValueError("unexpected or repeated phase")
            phase = order[index]
            moves = 0
            enters = {}
        elif raw.startswith(b"END "):
            if not phase or raw[4:].strip() != phase.encode():
                raise ValueError("mismatched phase boundary")
            expected = 100 if phase in ("cross", "reverse") else 0
            if moves != (0 if phase == "idle" else 600) or len(enters) != expected:
                raise ValueError(
                    f"{phase} saw {moves} moves and {len(enters)} focus changes"
                )
            if expected:
                targets = list(enters.values())
                if len(set(targets)) != 2 or targets != targets[:2] * 50:
                    raise ValueError(f"{phase} did not alternate two targets")
                if crossing and targets != crossing[::-1]:
                    raise ValueError("reverse did not retrace the same targets")
                crossing = targets
            results[phase] = {"moves": moves, "focus_changes": len(enters)}
            phase = None
        elif phase:
            if BUTTON.search(raw):
                raise ValueError(f"{phase} included a button event")
            if MOTION.search(raw):
                moves += 1
            if match := ENTER.search(raw):
                # Multiple keyboard bindings can receive the same enter serial.
                serial, target = match.groups()
                if enters.setdefault(serial, target) != target:
                    raise ValueError(f"{phase} reused a serial for different targets")
            elif b"-> wl_keyboard@" in raw and b".enter(" in raw:
                raise ValueError(f"{phase} contained an unreadable keyboard enter")
    if phase or "reverse" not in results:
        raise ValueError("incomplete pointer focus trial")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    try:
        with args.log.open("rb") as lines:
            print(json.dumps(validate(lines)))
    except OSError:
        parser.error("cannot read wire log")
    except ValueError as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
