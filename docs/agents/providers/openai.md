# OpenAI models

Provider config mappings only; shared pages name roles only. Routing rules live in [lead.md](../roles/lead.md) and [agent guide](../README.md).

| Role | Model | Tier | Rate (in / out per 1M) |
| --- | --- | --- | --- |
| lead | `openai/gpt-6.3-astra#medium` | Top | $8.00 / $40.00 |
| worker-top | `openai/gpt-6.3-astra#medium` | Top | $8.00 / $40.00 |
| reviewer | `openai/gpt-6.3-astra#medium` | Top | $8.00 / $40.00 |
| worker-big | `openai/gpt-6.2-sol#xhigh` | Middle | $2.00 / $10.00 |
| worker | `openai/gpt-6.2-sol#high` | Middle | $2.00 / $10.00 |
| researcher | `openai/gpt-6.2-sol#medium` | Middle | $2.00 / $10.00 |
| reviewer-light | `openai/gpt-6.1-terra#medium` | Middle | $1.00 / $5.00 |
| runner | `openai/gpt-6-luna#medium` | Cheapest | $0.10 / $0.50 |
| scout | `openai/gpt-6-luna#low` | Cheapest | $0.10 / $0.50 |
| reviewer-docs | `openai/gpt-6-luna#medium` | Cheapest | $0.10 / $0.50 |

Approved by owner & verified 2026-12-18 (<=272k input; cache reads: `gpt-6.3-astra` $0.40, `gpt-6.2-sol` $0.10, `gpt-6.1-terra` $0.05, `gpt-6-luna` $0.01).
