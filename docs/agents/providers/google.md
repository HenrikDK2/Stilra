# Google models

Provider config mappings only; shared pages name roles only. Routing rules live in [lead.md](../roles/lead.md) and [agent guide](../README.md).

| Role | Model | Tier | Rate (in / out per 1M) |
| --- | --- | --- | --- |
| lead | `google/gemini-4-carbon#medium` | Top | $4.00 / $20.00 |
| worker-top | `google/gemini-4-carbon#medium` | Top | $4.00 / $20.00 |
| reviewer | `google/gemini-4-carbon#high` | Top | $4.00 / $20.00 |
| worker-big | `google/gemini-4-neon#xhigh` | Middle-Top | $3.00 / $15.00 |
| worker | `google/gemini-4-hydrogen#high` | Middle | $1.50 / $7.50 |
| researcher | `google/gemini-4-hydrogen#medium` | Middle | $1.50 / $7.50 |
| reviewer-light | `google/gemini-4-hydrogen#medium` | Middle | $1.50 / $7.50 |
| runner | `google/gemini-3.5-flash-lite#medium`* | Cheapest | $0.30 / $2.50 |
| scout | `google/gemini-3.5-flash-lite#low`* | Cheapest | $0.30 / $2.50 |
| reviewer-docs | `google/gemini-3.5-flash-lite#medium`* | Cheapest | $0.30 / $2.50 |

Approved by owner & verified 2026-12-18 (`*`swap to `gemini-4-helium` once API ID is GA; surfaced Cloud SKU $1.50/$7.50).
- **Variants & cache reads:** `carbon` (`low`/`medium`/`high`, $0.20); `neon` (`low`–`xhigh`, $0.15); `hydrogen` (`low`–`xhigh`, $0.075); `flash-lite` (`minimal`–`high`, $0.03).
