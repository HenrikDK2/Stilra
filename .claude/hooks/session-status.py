"""Claude Code hooks for session-status tools (list_events, list_sessions).

pre:  deny list_events calls without `kinds` or with limit > 20.
post: replace list_events/list_sessions output with a slim summary; raw JSON goes to a file.
Fail open: any error leaves the call or output untouched.
"""

import json
import os
import sys
import tempfile

MAX_LIMIT = 20
DENY = (
    "list_events needs `kinds` (e.g. [\"assistant\",\"result\"]) and limit <= 20. "
    "Prefer get_session for status; the output is slimmed and the raw JSON saved to a file."
)


def pre(data):
    args = data.get("tool_input") or {}
    if not args.get("kinds") or int(args.get("limit") or 100) > MAX_LIMIT:
        return {
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": DENY,
            }
        }


def text_of(response):
    if isinstance(response, str):
        return response
    if isinstance(response, dict):
        response = response.get("content", response)
    if isinstance(response, list):
        return "\n".join(b.get("text", "") for b in response if isinstance(b, dict))
    return json.dumps(response)


def walk(node, out):
    if isinstance(node, dict):
        out.append(node)
        for v in node.values():
            walk(v, out)
    elif isinstance(node, list):
        for v in node:
            walk(v, out)


def content_text(node):
    c = node.get("content", node.get("text", ""))
    if isinstance(c, list):
        return " ".join(b.get("text", "") for b in c if isinstance(b, dict))
    return c if isinstance(c, str) else ""


def slim(raw):
    tree = json.loads(raw)
    nodes = []
    walk(tree, nodes)
    lines = []
    for n in nodes:
        if "status_bucket" in n:
            lines.append(f"{n.get('id') or n.get('session_id', '')} status_bucket={n['status_bucket']}")
    assistant = [n for n in nodes if n.get("type") == "assistant" or n.get("role") == "assistant"]
    for n in reversed(assistant):
        t = content_text(n) or content_text(n.get("message") or {})
        if t:
            lines.append("last assistant: " + t[-300:])
            break
    results = [n for n in nodes if n.get("type") == "result"]
    if results:
        r = results[-1]
        lines.append("last result: " + str(r.get("result") or r.get("subtype") or "")[:300])
    for n in nodes:
        err = n.get("error") or (n.get("is_error") and content_text(n))
        if err and isinstance(err, (str, dict)):
            lines.append("error: " + (err if isinstance(err, str) else json.dumps(err)))
    return lines


def post(data):
    raw = text_of(data.get("tool_response"))
    fd, path = tempfile.mkstemp(prefix="session-status-", suffix=".json")
    with os.fdopen(fd, "w") as f:
        f.write(raw)
    lines = slim(raw)
    if not lines:
        return None
    lines.append(f"raw JSON: {path}")
    return {
        "hookSpecificOutput": {
            "hookEventName": "PostToolUse",
            "updatedToolOutput": [{"type": "text", "text": "\n".join(lines)}],
        }
    }


def main():
    data = json.load(sys.stdin)
    if sys.argv[1:] == ["pre"]:
        out = pre(data)
    else:
        out = post(data)
    if out:
        print(json.dumps(out))


if __name__ == "__main__":
    try:
        main()
    except Exception:
        pass
