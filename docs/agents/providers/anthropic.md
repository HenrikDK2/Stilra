# Anthropic models

Provider config mappings only; shared pages name roles only. Routing rules live in [lead.md](../roles/lead.md) and [agent guide](../README.md).

| Role | Model | Tier | Rate (in / out per 1M) |
| --- | --- | --- | --- |
| lead | `claude-agent/opus#medium` | Top | $4.00 / $20.00 |
| worker-top | `claude-agent/opus#medium` | Top | $4.00 / $20.00 |
| reviewer | `claude-agent/opus#medium` | Top | $4.00 / $20.00 |
| worker-big | `claude-agent/sonnet#xhigh` | Middle | $2.00 / $10.00 |
| worker | `claude-agent/sonnet#high` | Middle | $2.00 / $10.00 |
| researcher | `claude-agent/sonnet#medium` | Middle | $2.00 / $10.00 |
| reviewer-light | `claude-agent/sonnet#medium` | Middle | $2.00 / $10.00 |
| runner | `claude-agent/haiku#medium` | Cheapest | $0.10 / $0.50 |
| scout | `claude-agent/haiku#medium` | Cheapest | $0.10 / $0.50 |
| reviewer-docs | `claude-agent/haiku#medium` | Cheapest | $0.10 / $0.50 |

Approved by owner & verified 2026-12-18 (cache reads: Opus 5.5 $0.20, Sonnet 5.5 $0.10, Haiku 5.5 $0.01; Haiku >100k input is $0.50/$2.50).
