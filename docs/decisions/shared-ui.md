# Shared UI ownership

**Decision:** keep layout, painting, focus, selection and transitions in the shared toolkit; apps own their state and actions. The [architecture](../development/architecture.md#app-api) and [design](../development/design.md) define the contract.

**Rationale:** shared controls maintain consistent interaction and appearance, avoid duplicated implementations and concentrate fixes in one owner.

**Tradeoff:** app-specific customization must work through shared contracts rather than independent implementations. The alternative of separate app widgets risks divergence.

Reconsider a boundary when a concrete use case cannot be supported cleanly without harming the shared abstraction. Review the evidence and alternatives with the lead; do not silently duplicate functionality.
