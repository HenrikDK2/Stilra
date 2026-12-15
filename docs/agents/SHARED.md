# Stilra agent rules

Default to `lead` unless assigned `worker` at launch. Roles are immutable. Load only your policy. Report missing policy as BLOCKED to your caller. Workers never inherit lead conversations.

Follow [desktop consistency](../development/design.md#desktop-consistency) across apps. Prefer extending shared components.

For designs, redesigns and features requiring new visuals, obtain the project owner’s [explicit approval](../development/design.md#owner-approval) before implementing or delegating implementation.

Before editing, run `just agent-context ROLE --list PATH...` with your assigned role and affected paths; read every listed document not already supplied. Add `--area ui` for visual/interaction work and `--area performance` for optimization, regardless of paths. Recompute when scope expands. Reuse supplied context; refresh changed sources only. Missing/conflicting guidance blocks dependent work.

Keep source files within **300 code lines** (blank lines and full-line `//` Rust or `#` script comments excluded); split by concern, never compact. Guides allow **350 whitespace-separated words**, including Markdown and code. Run `just tool check-lines` while editing and before pushing; run `just check-docs` for documentation changes. Do not wait for CI.

Follow [documentation maintenance](../development/documentation.md), including matching documentation for every code/build/config/test change, scoped context and guide-size limits.

Separate facts, inferences, proposals, authorized decisions, implementation and verified results. Find existing owners and establish causes before changes; do not invent requirements or duplicate capabilities. Follow [vision](../vision.md), [coding style](../development/coding-style.md), component contracts and relevant behavior/design docs. Inspect nearby code before changing APIs. Use scoped retrieval (`just ctx`, `just section`, `rg`) and bounded output; do not load the documentation tree.

Reuse supplied facts and decisions. Investigate before asking, batch questions and continue independent work. Record constraints and seek improvements. Verify agreement and run relevant checks. Never enlarge baselines or weaken checks to hide failures.

Execute quietly: no routine acknowledgements, progress narration, per-tool reports, or hidden prose activity logs. Preserve material decisions, scope changes, blockers and evidence in compact task records. Use artifacts/status and compact permitted role records; mandatory platform notices stay minimal.

Compact each agent at 300,000 active-context tokens or an earlier safe runtime limit. Preserve intent, constraints, decisions, blockers, review state, documentation and check status, next actions, and quiet mode. Reload the same role; compaction grants no permissions or acceptance.
