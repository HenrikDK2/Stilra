#!/usr/bin/env python3
"""Print a worker's final report from a saved list_events JSON file.

    python3 scripts/dev/last-report.py EVENTS.json [-n 1]

Replaces digging through the raw event JSON: prints the last N assistant text blocks
(default 1) in order, or the `result` text of the final result event when one exists.
Works on a file holding one list_events response, or several concatenated pages as a list.
"""

import argparse
import json
from pathlib import Path
import sys


def walk(node):
    """Yield every dict in a JSON value, parents before children, in document order."""
    if isinstance(node, dict):
        yield node

        for value in node.values():
            yield from walk(value)
    elif isinstance(node, list):
        for item in node:
            yield from walk(item)


def assistant_texts(document):
    """Return the text of each assistant message, oldest first."""
    texts = []

    for node in walk(document):
        content = node.get("content")
        role = node.get("role") or node.get("type")

        if role != "assistant" or not isinstance(content, (list, str)):
            continue

        if isinstance(content, str):
            blocks = [content]
        else:
            blocks = [
                block["text"]
                for block in content
                if isinstance(block, dict) and block.get("type") == "text" and block.get("text")
            ]

        if blocks:
            texts.append("\n".join(blocks))

    return texts


def final_results(document):
    return [
        node["result"]
        for node in walk(document)
        if node.get("type") == "result" and isinstance(node.get("result"), str)
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("events", type=Path)
    parser.add_argument("-n", type=int, default=1, help="how many trailing assistant texts")
    args = parser.parse_args()
    document = json.loads(args.events.read_text())
    results = final_results(document)

    if results:
        print(results[-1])

        return

    texts = assistant_texts(document)

    if not texts:
        sys.exit("No assistant text found. Fetch with kinds [assistant, result] and limit 100.")

    print("\n\n---\n\n".join(texts[-args.n :]))


if __name__ == "__main__":
    main()
