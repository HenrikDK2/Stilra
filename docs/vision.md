# Product vision

Stilra is a cohesive, predictable and efficient Linux desktop. Favor intentional features that improve everyday work over parity for its own sake.

- **Cohesion:** applications share visual language, interaction conventions and capabilities.
- **Performance:** pursue resource efficiency while preserving correctness and responsiveness. Resources must provide measurable benefit; conventional consumption is not evidence of optimality. Evaluate CPU, GPU, VRAM, RAM, latency and power together; investigate architectural alternatives when evidence warrants. Follow [performance methodology](development/performance.md) for optimization work.
- **Predictability:** equivalent actions behave consistently; make state and recovery clear.
- **Simplicity:** prefer focused components and reusable abstractions over feature-specific frameworks or speculative complexity.
- **Reliability:** cancellation, errors, accessibility and recovery are part of the feature, not optional polish.
- **Ownership:** give shared behavior one responsible implementation; preserve explicit component boundaries.
- **Intentionality:** add features for an identified need, not merely because another desktop has them.

These principles guide tradeoffs; they do not authorize new features or override [architecture](development/architecture.md), [design](development/design.md), [behavior contracts](contracts/README.md) or explicit owner intent. Changes to product direction require owner approval.
