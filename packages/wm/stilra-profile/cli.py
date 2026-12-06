"""Record or analyze a Stilra desktop profile."""

import argparse
import math
from pathlib import Path
import subprocess
import sys

from stilra_profile.record import record
from stilra_profile.report import report
from stilra_profile.rolling import bisect, flight_recorder, scenario, scenario_report
from stilra_profile.session import Session


def duration(value):
    try:
        seconds = float(value.removesuffix("s"))
    except ValueError:
        seconds = 0

    if not math.isfinite(seconds) or not 0 < seconds <= 86400:
        raise argparse.ArgumentTypeError("expected a duration between 0 and 86400 seconds")

    return seconds


def main():
    if sys.argv[1:2] == ["_rolling"]:
        flight_recorder(Session(), sys.argv[2], int(sys.argv[3]))
        return 0

    if sys.argv[1:2] == ["_worker"]:
        record(Session(), None, ready=True, perf="--no-perf" not in sys.argv[2:])
        return 0

    parser = argparse.ArgumentParser(prog="stilra-profile", description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    timed = commands.add_parser("record")
    timed.add_argument("duration", type=duration)
    timed.add_argument("--no-perf", action="store_true")
    start = commands.add_parser("start")
    start.add_argument("--no-perf", action="store_true")
    commands.add_parser("stop")
    commands.add_parser("status")

    for name in ("scenario", "bisect"):
        commands.add_parser(name).add_argument("--step", action="store_true")

    offline = commands.add_parser("report")
    offline.add_argument("directory", type=Path)
    args = parser.parse_args()

    if args.command == "report":
        if (args.directory / "scenario.json").exists():
            scenario_report(args.directory)
        else:
            report(args.directory)

        print(args.directory)
        return 0

    session = Session()

    match args.command:
        case "scenario":
            print(scenario(session, args.step))
        case "bisect":
            print(bisect(session, args.step))
        case "record":
            print(record(session, args.duration, perf=not args.no_perf))
        case "start":
            argv = [sys.executable, __file__, "_worker"]

            if args.no_perf:
                argv.append("--no-perf")

            child = subprocess.Popen(
                argv,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                start_new_session=True,
                text=True,
            )

            with child.stdout:
                path = child.stdout.readline().strip()

            if not path:
                return child.wait() or 1

            print(path)
        case "status":
            print(session.command("status") or "inactive")
        case "stop":
            path = session.command("stop")

            if path is None:
                raise ValueError("no profile active for this display")

            if not path:
                raise ValueError("profile finalization failed; see collector stderr")

            print(path)

    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, EOFError) as error:
        sys.exit(f"stilra-profile: {error}")
