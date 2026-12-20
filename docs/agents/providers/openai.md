# OpenAI models

## Codex sessions

Use the host’s available tools and authorized model and effort controls. Keep the inherited model unless a change is expressly authorized. Check actual agent capacity before delegating and apply the [lead’s limits](../roles/lead.md#workflow). Follow [shared rules](../rules/shared.md) even when the host supplies different tools.

## OpenCode mappings

The table maps repository roles to provider configurations. Codex sessions can expose different models, permissions and context limits.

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

Rates apply to <=272k input; cache reads: `gpt-6.3-astra` $0.40, `gpt-6.2-sol` $0.10, `gpt-6.1-terra` $0.05, `gpt-6-luna` $0.01.
