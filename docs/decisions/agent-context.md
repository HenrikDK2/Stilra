# Agent context separation

**Decision:** separate role instructions and task context rather than sharing a full conversation. See [agent workflow](../development/agent-workflow.md).

**Rationale:** independent assignments reduce irrelevant context, role confusion and accidental disclosure. Scoped context keeps authoritative project guidance available without loading the entire tree.

**Tradeoff:** the launcher must route and refresh guidance, maintain independent sessions and enforce permissions. A shared context would be simpler to launch but harder to audit and isolate.

Reconsider routing granularity when required guidance is missing or unnecessary material is loaded. Never mistake context filtering for filesystem or tool isolation.
