"""Record or analyze a Stilra desktop profile."""

import argparse
import json
import math
from pathlib import Path
import subprocess
import sys

from stilra_profile.ab import ab, markdown as ab_markdown
from stilra_profile.bundle import publish
from stilra_profile.record import record
from stilra_profile.compare import compare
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


def capture_options(parser):
    perf = parser.add_mutually_exclusive_group()
    perf.add_argument("--perf", action="store_true")
    perf.add_argument("--no-perf", dest="perf", action="store_false")
    parser.set_defaults(perf=False)
    parser.add_argument("--workload")


def finish(path, args):
    print(path)

    if not args.no_zip and (archive := publish(path)):
        print(f"zip: {archive}", file=sys.stderr, flush=True)


def main():
    if sys.argv[1:2] == ["_rolling"]:
        session = Session()
        stop = sys.argv[4:5] == ["stop"]

        try:
            flight_recorder(session, sys.argv[2], int(sys.argv[3]))
        finally:
            if stop:  # on-demand window: recording ends once the profile is saved
                session.request("stop")

        return 0

    if sys.argv[1:2] == ["_worker"]:
        worker = argparse.ArgumentParser()
        capture_options(worker)
        options = worker.parse_args(sys.argv[2:])
        record(Session(), None, ready=True, perf=options.perf, workload=options.workload)
        return 0

    parser = argparse.ArgumentParser(prog="stilra-profile", description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    timed = commands.add_parser("record")
    timed.add_argument("duration", type=duration)
    capture_options(timed)
    timed.add_argument("--no-zip", action="store_true", help="skip the upload zip in $HOME")
    capture_options(commands.add_parser("start"))
    commands.add_parser("stop").add_argument("--no-zip", action="store_true")
    commands.add_parser("status")
    commands.add_parser("trim")
    commands.add_parser("bundle").add_argument("directory", type=Path)

    guided = commands.add_parser("scenario")
    guided.add_argument("--step", action="store_true")
    guided.add_argument("--workload")
    guided.add_argument("--no-zip", action="store_true")
    split = commands.add_parser("bisect")
    split.add_argument("--step", action="store_true")
    split.add_argument("--no-zip", action="store_true")

    offline = commands.add_parser("report")
    offline.add_argument("directory", type=Path)

    for name in ("diff", "gate"):
        paired = commands.add_parser(name)
        paired.add_argument("baseline", type=Path)
        paired.add_argument("candidate", type=Path)
        paired.add_argument("--max-regression-percent", type=float, default=5)
        paired.add_argument("--min-frames", type=int, default=100)

    repeated = commands.add_parser(
        "ab", help="compare repeated captures per side with run-to-run noise (Welch 95%%)"
    )
    repeated.add_argument("--baseline", type=Path, nargs="+", required=True, metavar="DIR")
    repeated.add_argument("--candidate", type=Path, nargs="+", required=True, metavar="DIR")
    repeated.add_argument("--min-percent", type=float, default=2.0)
    repeated.add_argument("--markdown", action="store_true", help="print a table, not JSON")

    args = parser.parse_args()

    if args.command == "ab":
        if not math.isfinite(args.min_percent) or args.min_percent < 0:
            parser.error("--min-percent must be finite and nonnegative")

        result = ab(args.baseline, args.candidate, args.min_percent)
        print(ab_markdown(result) if args.markdown else json.dumps(result, indent=2))

        return {"invalid": 2, "regression": 1}.get(result["status"], 0)

    if args.command in ("diff", "gate"):
        limit = args.max_regression_percent

        if not math.isfinite(limit) or limit < 0 or args.min_frames < 1:
            parser.error(
                "comparison limits must be finite and nonnegative, with at least one frame"
            )

        result = compare(args.baseline, args.candidate, args.min_frames, limit)
        print(json.dumps(result, indent=2, allow_nan=False))

        if result["status"] == "invalid":
            return 2

        return int(args.command == "gate" and result["status"] == "regression")

    if args.command == "bundle":
        if not (archive := publish(args.directory)):
            return 1

        print(archive)
        return 0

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
            finish(scenario(session, args.step, args.workload), args)
        case "bisect":
            finish(bisect(session, args.step), args)
        case "record":
            finish(record(session, args.duration, perf=args.perf, workload=args.workload), args)
        case "start":
            argv = [sys.executable, __file__, "_worker"]

            if args.perf:
                argv.append("--perf")

            if args.workload is not None:
                argv.extend(("--workload", args.workload))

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
        case "trim":
            print(session.exchange("trim")[1])
        case "status":
            print(session.command("status") or "inactive")
        case "stop":
            path = session.command("stop")

            if path is None:
                raise ValueError("no profile active for this display")

            if not path:
                raise ValueError("profile finalization failed; see collector stderr")

            finish(path, args)

    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, EOFError) as error:
        sys.exit(f"stilra-profile: {error}")
