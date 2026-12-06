#!/usr/bin/env python3
"""Token audit measurements for Claude Code transcripts and Codex rollouts.

Usage:
    python3 -I measure.py --since 2026-12-05T21:29 --paths /tmp/token-optimizer-paths.txt
    python3 -I measure.py --since 2026-12-05T21:29 file1.jsonl file2.jsonl

`--paths` reads lines of "<size> <path>" or bare paths. `--since` is a UTC ISO prefix;
earlier entries are skipped (forked transcripts replay history). Sources are read-only.
Output is JSON on stdout. Claude: API usage fields, de-duplicated by message ID across
files. Codex: token_usage_record, de-duplicated by response_id. Character shares use
chars/4 and are approximate.
"""
import argparse
import collections
import json
import re

READ_ONLY = re.compile(r"^\s*(cat|ls|rg|grep|sed -n|head|tail|git (status|log|diff|show|worktree)|just (read|show|outline|section|review|journey-list))\b")
AGENT_DONE = re.compile(r"Agent \S+ .*(finished|closed|failed)", re.S)
THRESHOLDS = (150_000, 200_000, 250_000)


def text_of(content):
    if isinstance(content, str):
        return content
    parts = []
    for block in content or []:
        if isinstance(block, dict):
            parts.append(block.get("text") or json.dumps(block.get("content", "")) if block.get("type") == "tool_result" else block.get("text", ""))
    return "".join(str(part) for part in parts)


def classify_trigger(text):
    if "<paseo-message" in text or "agent-message" in text:
        return "agent_message"
    if AGENT_DONE.search(text[:400]):
        return "agent_finished"
    if "<task-notification" in text:
        return "task_notification"
    return "user_or_other"


def read_entries(path, since):
    with open(path) as handle:
        for line in handle:
            try:
                entry = json.loads(line)
            except ValueError:
                continue
            if entry.get("timestamp", since) >= since or entry.get("type") in ("token_usage_record",):
                yield entry


def claude(paths, since):
    messages = {}  # id -> (usage, ctx, tool_uses, trigger, has_text)
    chars = collections.Counter()
    tool_names, results, call_inputs = {}, [], {}
    reads = collections.Counter()
    seen_uuid = set()
    trigger_state = {"trigger": "start"}
    blocks = collections.Counter()
    guard_blocks = 0
    empty_polls = 0
    for path in paths:
        if "/.claude/" not in path:
            continue
        trigger = "start"
        for entry in read_entries(path, since):
            kind = entry.get("type")
            uuid = entry.get("uuid")
            if uuid and kind in ("user", "assistant", "attachment"):
                key = (kind, uuid)
                if key in seen_uuid:
                    continue
                seen_uuid.add(key)
            if kind == "attachment":
                attachment = entry["attachment"]
                label = attachment.get("type", "?")
                size = len(json.dumps(attachment))
                chars["attachment:" + label] += size
                if label == "queued_command":
                    trigger = classify_trigger(text_of(attachment.get("prompt")))
            elif kind == "user":
                content = entry["message"]["content"]
                if isinstance(content, str):
                    chars["user_text"] += len(content)
                    trigger = classify_trigger(content)
                    continue
                for block in content:
                    if block.get("type") == "text":
                        chars["user_text"] += len(block["text"])
                        trigger = classify_trigger(block["text"])
                    elif block.get("type") == "tool_result":
                        body = text_of(block.get("content"))
                        if isinstance(block.get("content"), list):
                            body = "".join(str(item.get("text", "")) for item in block["content"])
                        chars["tool_result"] += len(body)
                        name = tool_names.get(block.get("tool_use_id"), "?")
                        results.append((len(body), name, call_inputs.get(block.get("tool_use_id"), "")[:120]))
                        blocks[name] += len(body)
                        if len(body.strip()) < 40:
                            empty_polls += 1
                        if block.get("is_error") and re.search(r"token-guard|hook|blocked|denied", body, re.I):
                            guard_blocks += 1
                        trigger = "tool_result"
            elif kind == "assistant":
                message = entry["message"]
                usage = message.get("usage") or {}
                ident = message.get("id")
                uses, has_text = 0, False
                for block in message.get("content", []):
                    block_type = block.get("type")
                    if block_type == "text":
                        chars["assistant_text"] += len(block["text"])
                        has_text = True
                    elif block_type == "thinking":
                        chars["thinking"] += len(block.get("thinking", ""))
                    elif block_type == "tool_use":
                        uses += 1
                        encoded = json.dumps(block["input"], sort_keys=True)
                        chars["tool_call"] += len(encoded)
                        tool_names[block["id"]] = block["name"]
                        call_inputs[block["id"]] = encoded
                        if block["name"] in ("Read", "Bash", "Grep"):
                            reads[(block["name"], encoded)] += 1
                previous = messages.get(ident)
                if previous is None:
                    messages[ident] = [usage, uses, trigger, has_text, ""]
                    trigger = "assistant_continue"
                else:
                    previous[1] += uses
                    previous[3] |= has_text
                    if usage.get("output_tokens", 0) >= previous[0].get("output_tokens", 0):
                        previous[0] = usage
    totals = collections.Counter()
    above = collections.Counter()
    by_trigger = collections.defaultdict(lambda: collections.Counter())
    for usage, uses, trigger, has_text, _ in messages.values():
        read = usage.get("cache_read_input_tokens", 0)
        create = usage.get("cache_creation_input_tokens", 0)
        fresh = usage.get("input_tokens", 0)
        out = usage.get("output_tokens", 0)
        ctx = read + create + fresh
        totals.update(cache_read=read, cache_create=create, input=fresh, output=out, turns=1)
        for limit in THRESHOLDS:
            if ctx > limit:
                above[f"read_above_{limit // 1000}k"] += read
        by_trigger[trigger].update(turns=1, cache_read=read, no_tool=int(uses == 0))
    repeated = [(count, name, inp[:100]) for (name, inp), count in reads.most_common(15) if count > 2]
    return {
        "totals": dict(totals),
        "above": dict(above),
        "chars_approx": dict(chars.most_common()),
        "by_trigger": {key: dict(value) for key, value in by_trigger.items()},
        "largest_results": sorted(results, reverse=True)[:10],
        "result_chars_by_tool": dict(blocks.most_common(8)),
        "repeated_calls": repeated,
        "empty_results": empty_polls,
        "guard_blocks": guard_blocks,
        "min_context": min((sum(u.get(k, 0) for k in ("input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")) for u, *_ in messages.values() if u), default=0),
    }


def codex(path, since):
    seen = set()
    totals = collections.Counter()
    above = collections.Counter()
    prefix = None
    calls, outputs = [], collections.OrderedDict()
    compactions = 0
    inner = collections.Counter()
    prefix_chars = collections.Counter()
    peak = 0
    for entry in read_entries(path, since):
        payload = entry.get("payload", {})
        if prefix is None and entry["type"] == "response_item":
            prefix_chars[f"{payload.get('type')}:{payload.get('role')}"] += len(json.dumps(payload))
        if entry["type"] == "compacted":
            compactions += 1
        elif entry["type"] == "token_usage_record":
            if payload.get("response_id") in seen:
                continue
            seen.add(payload.get("response_id"))
            usage = payload["usage"]
            prefix = usage["input_tokens"] if prefix is None else prefix
            peak = max(peak, usage["input_tokens"])
            totals.update(input=usage["input_tokens"], cached=usage["cached_input_tokens"], output=usage["output_tokens"], turns=1)
            for limit in THRESHOLDS:
                if usage["input_tokens"] > limit:
                    above[f"input_above_{limit // 1000}k"] += usage["input_tokens"]
        elif payload.get("type") == "custom_tool_call":
            command = payload.get("input", "")
            calls.append(command)
            for name in re.findall(r"tools\.(\w+)", command):
                inner[name] += 1
        elif payload.get("type") == "custom_tool_call_output":
            body = text_of(payload.get("output"))
            match = re.search(r"original_token_count\\?\":(\d+)", body)
            outputs[payload.get("call_id")] = (int(match.group(1)) if match else len(body) // 4, body[:0])
    sizes = sorted((size for size, _ in outputs.values()), reverse=True)
    identical = collections.Counter(calls)
    batched_candidates = sum(1 for call in calls if len(call.splitlines()) <= 3 and READ_ONLY.search(re.sub(r"^.*?cmd:`", "", call, flags=re.S)))
    return {
        "totals": dict(totals), "above": dict(above), "first_input": prefix,
        "peak_input": peak, "prefix_chars": dict(prefix_chars),
        "compactions": compactions, "tool_calls": len(calls), "inner_tools": dict(inner),
        "output_tokens_total": sum(sizes), "largest_outputs_tokens": sizes[:5],
        "outputs_over_3k": sum(1 for size in sizes if size > 3000),
        "empty_outputs": sum(1 for size in sizes if size < 15),
        "repeated_identical_calls": sum(count - 1 for count in identical.values() if count > 1),
        "short_read_only_calls": batched_candidates,
    }


WASTE_PATTERNS = {
    "git_listing_unbounded": r"git (?:branch(?: -a?vv?)?|worktree list|log --oneline)\s*(?:$|[;&\n])",
    "startup_discovery": r"git rev-parse main|taskset -pc|command -v nix|git worktree list",
    "heredoc_file_write": r"python3?\s+-\s*<<.*write_text|cat\s*>\s*\S+\s*<<",
    "wrapped_command": r"^\s*(?:taskset -c \S+ )?(?:nix develop -c )?(?:ba)?sh -c ",
    "dirty_tree_warning": r"warning: Git tree .* is dirty",
}
FAILED_OUTPUT = re.compile(r"FAILED \(|Traceback \(most recent call last\)")


def tool_outputs(path):
    """Yield the text of each tool output in a Claude transcript or Codex rollout."""
    for entry in read_entries(path, "0"):
        payload = entry.get("payload") or {}
        if payload.get("type") == "custom_tool_call_output":
            body = text_of(payload.get("output"))
            decoded = re.search(r'\{"chunk_id".*', body, re.S)
            try:
                body = json.loads(decoded.group(0)).get("output", body) if decoded else body
            except ValueError:
                pass
            yield body
        for block in (entry.get("message") or {}).get("content") or []:
            if isinstance(block, dict) and block.get("type") == "tool_result":
                yield text_of([block])


def waste(paths):
    """Count tool-output waste patterns and failure-output tokens (approximate, chars/4)."""
    found, tokens, seen = collections.Counter(), collections.Counter(), set()
    for path in paths:
        for body in tool_outputs(path):
            if hash(body) in seen:
                continue
            seen.add(hash(body))
            for name, pattern in WASTE_PATTERNS.items():
                found[name] += len(re.findall(pattern, body, re.M))
            if FAILED_OUTPUT.search(body):
                tokens["failure_outputs"] += len(body) // 4
    return {"pattern_counts": dict(found), "tokens": dict(tokens), "unique_outputs": len(seen)}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--since", required=True)
    parser.add_argument("--paths")
    parser.add_argument("files", nargs="*")
    args = parser.parse_args()
    paths = list(args.files)
    if args.paths:
        paths += [line.split(None, 1)[-1].strip() for line in open(args.paths) if line.strip()]
    report = {"claude": claude(paths, args.since), "codex": {}, "waste": waste(paths)}
    for path in paths:
        if "/.codex/" in path:
            report["codex"][path.rsplit("-", 1)[-1][:8] + path.rsplit("rollout-", 1)[-1][:19]] = codex(path, args.since)
    print(json.dumps(report, indent=1, default=list))


if __name__ == "__main__":
    main()
