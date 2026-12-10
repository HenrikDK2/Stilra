"""Batch merge: one squash commit per branch stacked in the scratch worktree, one gate run.

On a gate failure it bisects by branch (the smallest failing prefix names the culprit), drops
that branch, re-gates the rest and lands only stacks a gate passed on the exact tree. Failing
and conflicting branches are reported; nothing ungated is landed or pushed.
"""

import sys

from lead_handoff import ROOT, git
import lead_journal
from lead_merge import commit, gate, land, open_work, squash, verdict, wgit


def build(work, base, branches, texts):
    """Reset `work` to `base`, stack one squash per branch: ([(branch, sha)], {branch: why})."""
    wgit(work, "checkout", "-q", "-f", "--detach", base)
    wgit(work, "clean", "-fdq")
    stacked = []
    skipped = {}

    for branch in branches:
        if reason := squash(work, branch):
            skipped[branch] = reason
        elif not wgit(work, "diff", "--cached", "--name-only"):
            skipped[branch] = "nothing to merge (already in the lead branch)"
        else:
            stacked.append((branch, commit(work, texts[branch])))

    return stacked, skipped


def probe(work, base, branches, texts, skips, entries):
    """Build and gate a stack: (passes, report lines, known-red note, tree, skipped)."""
    stacked, skipped = build(work, base, branches, texts)
    code, output = gate(work, skips)
    passes, report, red = verdict(code, output, entries, work)
    tree = wgit(work, "rev-parse", "HEAD^{tree}")
    names = ",".join(branch.split("/")[-1] for branch, _ in stacked)
    print(f"gate [{names}]: {'ok' if passes else 'FAILED'}", flush=True)

    return passes, report, red, tree, skipped


def stack(branches, texts, base, skips, entries, tags, note):
    """Gate, bisect, land and record `branches`; exit non-zero when any branch did not land."""
    work = open_work(base, False)
    good, failed, pending = [], {}, list(branches)
    passed = (None, "", [])

    while pending:
        # Branches that conflict with the stack so far drop out before any gate runs.
        _, skipped = build(work, base, good + pending, texts)
        failed.update({branch: [reason] for branch, reason in skipped.items()})
        pending = [branch for branch in pending if branch not in skipped]

        if not pending:
            break

        ok, report, red, tree, _ = probe(work, base, good + pending, texts, skips, entries)

        if ok:
            good, pending, passed = good + pending, [], (tree, red, report)
            break

        low, high = 0, len(pending)

        while high - low > 1:
            mid = (low + high) // 2
            ok, found, red, tree, _ = probe(work, base, good + pending[:mid], texts, skips, entries)

            if ok:
                low, passed = mid, (tree, red, found)
            else:
                high, report = mid, found

        failed[pending[high - 1]] = report
        good += pending[:low]
        pending = pending[high:]

    landed = []

    if good:
        if passed[1]:
            texts = {**texts, **{b: f"{texts[b].rstrip()}\n\ngate: {passed[1]}\n" for b in good}}

        stacked, _ = build(work, base, good, texts)

        if wgit(work, "rev-parse", "HEAD^{tree}") != passed[0]:
            sys.exit("internal: rebuilt stack differs from the gated tree; nothing landed")

        land(stacked[-1][1], base, work, entries)
        shas = git("rev-list", "--reverse", "-n", str(len(good)), "HEAD").split()
        landed = [(branch, git("rev-parse", "--short", sha)) for branch, sha in zip(good, shas)]

    suffix = f"; {note}" if note else ""
    suffix += f"; {passed[1]}" if passed[1] else ""

    for branch, sha in landed:
        subject = texts[branch].splitlines()[0][:70]
        tag = tags.get(branch) or branch.split("/")[-1]
        lead_journal.merged(ROOT, tag, f"{tag} MERGED {sha} ({subject}); gate ok{suffix}")

    if landed:
        git("push", "-q", "origin", "HEAD")
        print("merged " + ", ".join(f"{branch.split('/')[-1]} {sha}" for branch, sha in landed))
        print("\n".join(passed[2][1:]))

    for branch, report in failed.items():
        print(f"FAILED {branch}:")
        print("\n".join(f"  {line}" for line in report[:8]))

    if failed:
        why = "; ".join(f"{branch}: {report[0][:100]}" for branch, report in failed.items())
        sys.exit(f"{len(failed)} of {len(branches)} branches did not land ({why})")
