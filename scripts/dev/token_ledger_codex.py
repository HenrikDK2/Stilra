"""Codex rollout parser for token_ledger.py (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`).

Rollout lines are {timestamp, type, payload}: `session_meta`, `turn_context` (model),
`response_item` (messages, reasoning, function calls and outputs), `event_msg` `token_count`
(usage of the last request; OpenAI input tokens include the cached ones) and `compacted`.
"""

import json

from token_ledger import Row, _lines, size, stamp, tool_class


def parse_codex(path):
    """Codex rollout: one call row per token_count event with new usage."""
    rows, uses, model, total, state = [], {}, "", None, {"output": 0}
    session = str(path).rsplit("/", 1)[-1].removeprefix("rollout-")[-44:-6][-8:]

    for line in _lines(path):
        if not line.strip():
            continue

        record = json.loads(line)
        kind, ts = record.get("type"), stamp(record.get("timestamp"))
        payload = record.get("payload") or {}
        item = payload.get("type", "")

        if kind == "session_meta":
            session = str(payload.get("id", session))[:8]
        elif kind == "turn_context":
            model = payload.get("model", model)
        elif kind == "compacted":
            rows.append(Row(session, ts, "compact", bytes=size(payload.get("message"))))
        elif kind == "event_msg" and item == "token_count":
            info = payload.get("info") or {}
            last, now = info.get("last_token_usage"), info.get("total_token_usage")

            if not last or now == total:
                continue

            total = now
            cached = last.get("cached_input_tokens", 0)
            rows.append(
                Row(
                    session,
                    ts,
                    "call",
                    model,
                    last.get("input_tokens", 0) - cached,
                    cached,
                    0,
                    0,
                    last.get("output_tokens", 0),
                    last.get("reasoning_output_tokens", 0),
                    "text",
                )
            )
            at = len(rows) - 1

            while at > 0 and rows[at - 1].kind == "tool_use":
                at -= 1

            call = rows.pop()
            call.bytes, state["output"] = state["output"], 0
            call.name = rows[at].name if at < len(rows) else "text"
            rows.insert(at, call)
        elif kind == "response_item":
            codex_item(rows, uses, state, (session, ts), payload)

    return rows


def codex_item(rows, uses, state, where, payload):
    session, ts = where
    item = payload.get("type", "")

    if item in ("function_call", "custom_tool_call", "local_shell_call"):
        name = payload.get("name") or ("local_shell" if item == "local_shell_call" else "?")
        arguments = payload.get("arguments") or payload.get("input") or payload.get("action")

        try:
            parsed = json.loads(arguments) if isinstance(arguments, str) else arguments
        except ValueError:
            parsed = {"command": arguments} if name != "apply_patch" else {}

        cls, key = tool_class(name, parsed)
        uses[payload.get("call_id")] = (name, cls, key)
        rows.append(
            Row(session, ts, "tool_use", name=name, cls=cls, key=key, bytes=size(arguments))
        )
    elif item in ("function_call_output", "custom_tool_call_output"):
        name, cls, key = uses.get(payload.get("call_id"), ("?", "", ""))
        body = payload.get("output")
        rows.append(Row(session, ts, "tool_result", name=name, cls=cls, key=key, bytes=size(body)))
    elif item == "message" and payload.get("role") in ("user", "developer"):
        text = "".join(c.get("text", "") for c in payload.get("content") or [])
        what = "user" if payload.get("role") == "user" else "reminder"
        rows.append(Row(session, ts, what, cls=payload.get("role"), bytes=size(text)))
    elif item in ("message", "reasoning"):
        parts = payload.get("content") or payload.get("summary") or []
        state["output"] += sum(size(c.get("text")) for c in parts if isinstance(c, dict))
