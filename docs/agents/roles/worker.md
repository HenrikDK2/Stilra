# Stilra regression tests and handoff

Confirm your branch, base and owned paths. Check the [coding style](../../development/coding-style.md). Write tests for three failure modes first. Use the [domain checklists](../checklists/README.md) to cover errors and the smallest valid inputs. Find sibling sites with `git grep -n` and list the ones checked.

Run the affected tests and lint. Commit only your changes. Give the [runner](runner.md) affected crate and test names, a [mutation](../../development/agent-tools.md) for each new check and any required allocation counters, journeys or pixel captures. Mark pending evidence explicitly.
