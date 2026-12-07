"""Deliver a handoff line to the agent that started this Paseo assignment.

Claude's built-in SendMessage reaches only Claude sessions by name, so a Paseo
agent ID sent through it is unreachable whenever the lead runs on another
provider. Delivering through the Paseo CLI works for every provider.
"""

import os
import subprocess
import sys

from agent_cleanup_state import paseo


def deliver(line):
    agent = os.environ.get("PASEO_AGENT_ID", "").strip()

    if not agent:
        return

    try:
        lead = paseo("inspect", agent).get("ParentAgentId")

        if not lead:
            raise ValueError("this agent has no parent agent")

        paseo("send", lead, "--prompt", line, "--behavior", "queue", "--no-wait")
    except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        print(
            f"Lead delivery failed: {error}. Send the line above with Paseo "
            "send_agent_prompt to the lead's agent ID.",
            file=sys.stderr,
        )
    else:
        print(f"Delivered to lead {lead}.", file=sys.stderr)
