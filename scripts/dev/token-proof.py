#!/usr/bin/env python3
"""Phase 2 proof (WP 2.5): token cost of pinned tasks before and after, from transcripts.

    scripts/dev/token-proof.py sample SPEC...       cost, calls, context and cost terms per session
    scripts/dev/token-proof.py tasks                the six pinned tasks (two per tier)
    scripts/dev/token-proof.py prepare TAG          commands for a rerun: base + current workflow
    scripts/dev/token-proof.py compare TAG=SPEC...  after-runs against the Phase 1 numbers

SPEC is a transcript (`~/.claude/projects/<slug>/<id>.jsonl`), a text file holding
`transcript-stats.py` output, or `git:REF` (a worker "p2 stats" commit body). Text samples
carry only the coarse classes (prefix, tool results by tool, own output, reminders).
`compare` passes when the summed cost of all compared tasks falls by >= 25 % and every
task reports `--gate TAG=green`; gate results come from the lead's acceptance, not from here.
"""

import argparse
import re
import subprocess
import sys

from token_model import PRICES, TERMS, Sample, parse_jsonl, tier

# tag: (tier, kind, branch of the Phase 1 run, base commit, cost_usd, calls, first-call tokens)
# Cost from get_session (.agents/p2-data/phase1-sessions.tsv); calls/first from the worker's
# "p2 stats" commit body, None where the session posted none.
TASKS = {
    "PHB": ("opus", "port", "phb-port-hdr-b", "ef71e92168f4", 11.75, 284, 23_000),
    "TC": ("opus", "feature", "tc-test-control", "0f2f92e593fb", 7.14, 135, 23_000),
    "PNT": ("sonnet", "port", "pnt-port-notifications", "ef71e92168f4", 4.06, 177, 23_000),
    "FL2": ("sonnet", "fix", "fl2-load-flakes", "a75a2cdba679", 1.94, None, None),
    "CI": ("haiku", "inventory", "ci-case-inventory", "e402ab537103", 0.54, None, None),
    "BA": ("haiku", "audit", "ba-branch-audit", "eac5213df274", 0.04, None, None),
}
# Tier of the Phase 1 sessions whose "p2 stats" bodies are samples.
SAMPLE_TIERS = {"T2": "opus", "PHA": "opus", "HC": "opus", **{t: v[0] for t, v in TASKS.items()}}
# Paths that carry the agent workflow; a rerun overlays them from main onto the task base.
WORKFLOW = (".claude", "AGENTS.md", "docs/workflow", "scripts/hooks", "scripts/dev")
TARGET = 0.25

NUMBER = r"([\d.]+)"
CLASSES = {
    "fixed prefix": "prefix",
    "assistant output": "own output",
    "reminders": "reminders",
    "tool results": "tool results",
}
TOOL_TERMS = {"Bash": "bash output", "Read": "file reads", "Agent": "subagent"}


def text_samples(text, name):
    """Samples from `transcript-stats.py` output; several reports split at 'calls N, span'."""
    parts = re.split(r"(?m)^(?=\s*calls \d+, span)", text)
    found = [part for part in parts if re.search(r"calls \d+, span", part)]
    tag = re.search(r"p2 stats (\w+)", text)
    base = tag.group(1) if tag else name

    return [
        one_text(part, base if len(found) == 1 else f"{base}#{i + 1}")
        for i, part in enumerate(found)
    ]


def one_text(text, name):
    sample = Sample(name, model=SAMPLE_TIERS.get(name.split("#")[0], "?"))
    sample.calls = int(re.search(r"calls (\d+)", text).group(1))
    context = re.search(r"context mean (\d+)K max (\d+)K first (\d+)K", text)

    if context:
        sample.mean, sample.peak, sample.first = (int(v) * 1000 for v in context.groups())

    usage = re.search(rf"cache_read {NUMBER}M cache_write {NUMBER}M output {NUMBER}K", text)

    if usage:
        read, write, out = (float(v) for v in usage.groups())
        sample.usage.update(
            cache_read_input_tokens=read * 1e6,
            cache_creation_input_tokens=write * 1e6,
            output_tokens=out * 1e3,
        )

    shares = {}

    for label, millions, percent in re.findall(
        r"(tool results|fixed prefix|assistant output|reminders):?\s+(?:([\d.]+)M\s+\()?(\d+)%",
        text,
    ):
        read = sample.usage["cache_read_input_tokens"]
        shares[CLASSES[label]] = float(millions) * 1e6 if millions else read * int(percent) / 100

    tools = {}

    for tool, _calls, size in re.findall(r"([\w.-]+):? (\d+) calls,? (\d+) B results", text):
        tools[tool.removeprefix("mcp__claude-code-remote__")] = int(size)

    split_tools(sample, shares, tools)
    sample.refusals = count_refusals(text)

    return sample


def split_tools(sample, shares, tools):
    results = shares.pop("tool results", 0)
    total = sum(tools.values()) or 1

    for term, value in shares.items():
        sample.resident[term] += value

    for tool, size in tools.items():
        if tool in ("ReadNotifications", "send_message"):
            term = "messages"
        elif tool in TOOL_TERMS:
            term = TOOL_TERMS[tool]
        else:
            term = "mcp" if tool[0].islower() else "other"

        sample.resident[term] += results * size / total


def count_refusals(text):
    """Sum of `xN` on refusal lines and on lines indented deeper below a 'refusals:' line."""
    count, indent = 0, None

    for line in text.splitlines():
        stripped = line.strip()
        depth = len(line) - len(line.lstrip())

        if re.match(r"refusals?\b", stripped):
            count += sum(int(n) for n in re.findall(r"x(\d+)", stripped))
            indent = depth
        elif indent is not None and stripped and depth > indent:
            count += sum(int(n) for n in re.findall(r"x(\d+)", stripped))
        else:
            indent = None

    return count


def load(spec):
    if spec.startswith("git:"):
        body = subprocess.run(
            ["git", "log", "-1", "--format=%B", spec[4:]],
            capture_output=True,
            text=True,
            check=True,
        ).stdout

        return text_samples(body, spec[4:].rsplit("/", 1)[-1])

    if spec.endswith(".jsonl"):
        return [parse_jsonl(spec)]

    with open(spec, encoding="utf-8") as handle:
        return text_samples(handle.read(), spec.rsplit("/", 1)[-1])


def row(sample):
    usage = sample.usage
    return (
        f"{sample.name:<14} {tier(sample.model):<6} ${sample.cost():6.2f} calls {sample.calls:4d} "
        f"first {sample.first / 1e3:3.0f}K mean {sample.mean / 1e3:3.0f}K "
        f"read {usage['cache_read_input_tokens'] / 1e6:5.1f}M "
        f"write {usage['cache_creation_input_tokens'] / 1e6:4.2f}M "
        f"out {usage['output_tokens'] / 1e3:4.0f}K refusals {sample.refusals} "
        f"compactions {sample.compactions}"
    )


def terms(sample, field, width=5):
    values = getattr(sample, field)
    whole = sum(values.values()) or 1
    read_price = PRICES[tier(sample.model)][2]
    order = [t for t in TERMS if t in values] + sorted(set(values) - set(TERMS))
    ranked = sorted(order, key=lambda t: -values[t])[: width * 3]

    return f"  {field}: " + ", ".join(
        f"{t} {values[t] / whole:.0%} ${values[t] * read_price / 1e6:.2f}" for t in ranked
    )


def sample_command(specs, default_tier=None):
    for spec in specs:
        for sample in load(spec):
            sample.model = default_tier if sample.model == "?" and default_tier else sample.model
            print(row(sample))
            print(terms(sample, "resident"))

            if sample.activity:
                print(terms(sample, "activity"))


def tasks_command():
    print("tag  tier   kind       branch                  base          $before calls first")

    for tag, (tr, kind, branch, base, cost, calls, first) in TASKS.items():
        first_k = f"{first // 1000}K" if first else "?"
        print(
            f"{tag:<4} {tr:<6} {kind:<10} {branch:<23} {base} {cost:7.2f} "
            f"{calls or '?':>5} {first_k:>5}"
        )


def prepare_command(tag):
    tr, _kind, branch, base, *_ = TASKS[tag]
    print(
        f"git fetch -q origin main worker/{branch}\n"
        f"git checkout -B proof/{tag.lower()} {base}\n"
        f"git restore --source=origin/main --staged --worktree -- {' '.join(WORKFLOW)}\n"
        f"git commit -qm 'proof {tag}: current workflow on Phase 1 base' -- {' '.join(WORKFLOW)}\n"
        f"git push -u origin proof/{tag.lower()}\n"
        f"# dispatch: model {tr}, source_revision proof/{tag.lower()}, the original {tag} brief\n"
        f"# verbatim with 'branch: proof/{tag.lower()}-run'\n"
        f"# afterwards: token-proof.py compare {tag}=SPEC"
    )


def compare_command(pairs, gates):
    before = after = 0.0
    green = True
    print("tag  tier   $before $after  change  calls        first      gate")

    for pair in pairs:
        tag, spec = pair.split("=", 1)
        tr, _kind, _branch, _base, cost, calls, first = TASKS[tag]
        sample = load(spec)[-1]
        sample.model = sample.model if sample.model != "?" else tr
        now = sample.cost()
        before, after = before + cost, after + now
        gate = gates.get(tag, "unknown")
        green &= gate == "green"
        print(
            f"{tag:<4} {tr:<6} {cost:7.2f} {now:6.2f} {now / cost - 1:+7.0%}  "
            f"{calls or '?'}->{sample.calls:<6} "
            f"{(first or 0) // 1000}K->{sample.first // 1000}K  {gate}"
        )

    change = after / before - 1 if before else 0
    verdict = "PASS" if green and change <= -TARGET else "FAIL"
    print(f"total ${before:.2f} -> ${after:.2f} ({change:+.0%}), target -{TARGET:.0%}: {verdict}")

    return 0 if verdict == "PASS" else 1


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="command", required=True)
    sample = sub.add_parser("sample")
    sample.add_argument("specs", nargs="+")
    sample.add_argument("--tier", choices=PRICES, help="tier of text samples with an unknown tag")
    sub.add_parser("tasks")
    sub.add_parser("prepare").add_argument("tag", choices=TASKS)
    compare = sub.add_parser("compare")
    compare.add_argument("pairs", nargs="+", metavar="TAG=SPEC")
    compare.add_argument("--gate", action="append", default=[], metavar="TAG=green|red")
    args = parser.parse_args(argv)

    if args.command == "sample":
        sample_command(args.specs, args.tier)
    elif args.command == "tasks":
        tasks_command()
    elif args.command == "prepare":
        prepare_command(args.tag)
    else:
        return compare_command(args.pairs, dict(g.split("=", 1) for g in args.gate))

    return 0


if __name__ == "__main__":
    sys.exit(main())
