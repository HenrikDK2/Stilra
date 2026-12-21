import assert from "node:assert/strict"
import { test } from "node:test"
import {
  BAND_PROFILES,
  BAND_TIERS,
  ROLE_NAMES,
  createRouterState,
  createSessionRouterRegistry,
  formatModelSpec,
  inferProfileFromModel,
  inferProviderFromError,
  isQuotaOrRateLimitError,
  markDegraded,
  nextHealthyProfile,
  resolveBandModel,
  resolveRoleModel,
  routeSubagentInput,
  setDetectedProfile,
  type ProfileName,
} from "./router.ts"

test("all 6 profiles define all 6 roles and 3 bands with valid providerID and id", () => {
  const profiles: ProfileName[] = [
    "claude-agent",
    "google-ai-plan",
    "google-hybrid",
    "google",
    "anthropic",
    "openai",
  ]
  assert.deepEqual(ROLE_NAMES, ["lead", "worker", "worker-big", "reviewer", "runner", "scout"])
  for (const profile of profiles) {
    assert.ok(BAND_PROFILES[profile], `missing profile ${profile}`)
    assert.ok(BAND_TIERS[profile], `missing tiers ${profile}`)
    for (const band of [1, 2, 3] as const) {
      const tier = BAND_TIERS[profile][band]
      assert.ok(tier?.providerID.length > 0)
      assert.ok(tier?.id.length > 0)
    }
    for (const role of ROLE_NAMES) {
      const spec = BAND_PROFILES[profile][role]
      assert.ok(spec, `missing role ${role} in ${profile}`)
      assert.ok(spec.providerID.length > 0)
      assert.ok(spec.id.length > 0)
    }
  }
})

test("google profiles never reference non-existent google/gemini-4-neon and worker-big uses top tier", () => {
  for (const profile of ["google-ai-plan", "google-hybrid", "google"] as const) {
    for (const role of ROLE_NAMES) {
      const spec = BAND_PROFILES[profile][role]
      assert.notEqual(
        `${spec.providerID}/${spec.id}`,
        "google/gemini-4-neon",
        `${profile}.${role} must not use google/gemini-4-neon`,
      )
    }
    for (const band of [1, 2, 3] as const) {
      const tier = BAND_TIERS[profile][band]
      assert.notEqual(`${tier.providerID}/${tier.id}`, "google/gemini-4-neon")
    }
  }
  assert.equal(BAND_PROFILES["google-ai-plan"].runner.id, "gemini-3.5-flash-lite")
  assert.equal(BAND_PROFILES["google-hybrid"].worker.id, "gemini-helium")
  assert.equal(BAND_PROFILES["google-hybrid"].reviewer.id, "gemini-helium")
  assert.equal(formatModelSpec(BAND_PROFILES["google-hybrid"].reviewer), "google/gemini-helium#high")
  assert.equal(formatModelSpec(BAND_PROFILES["google-ai-plan"].reviewer), "google-ai-plan/gemini-4-neon#medium")
  assert.equal(formatModelSpec(BAND_PROFILES.google.reviewer), "google/gemini-helium#high")
  assert.equal(formatModelSpec(BAND_PROFILES["claude-agent"].reviewer), "claude-agent/sonnet#high")
  assert.equal(formatModelSpec(BAND_PROFILES.anthropic.reviewer), "anthropic/claude-sonnet-5-6#high")
  assert.equal(formatModelSpec(BAND_PROFILES.openai.reviewer), "openai/gpt-6.2-sol#high")
  assert.equal(formatModelSpec(BAND_PROFILES["google-hybrid"]["worker-big"]), "google-ai-plan/gemini-4-neon#high")
  assert.equal(formatModelSpec(BAND_PROFILES["google-ai-plan"]["worker-big"]), "google-ai-plan/gemini-4-neon#high")
  assert.equal(formatModelSpec(BAND_PROFILES.google["worker-big"]), "google/gemini-helium#high")
  assert.equal(formatModelSpec(BAND_PROFILES["claude-agent"]["worker-big"]), "claude-agent/opus#high")
  assert.equal(formatModelSpec(BAND_PROFILES.anthropic["worker-big"]), "anthropic/claude-opus-5-6#high")
  assert.equal(formatModelSpec(BAND_PROFILES.openai["worker-big"]), "openai/gpt-6.3-astra#high")
  assert.equal(BAND_TIERS.google[1].id, "gemini-3.5-flash-lite")
})

test("honors explicit band and variant overrides when routing a core role", () => {
  const state = createRouterState({ provider: "claude-agent" })

  const bigWorker: Record<string, unknown> = { agent: "worker-big", prompt: "large refactor" }
  const rb0 = routeSubagentInput(state, bigWorker)
  assert.equal(rb0.mutated, true)
  assert.equal(rb0.band, 3)
  assert.equal(bigWorker.model, "claude-agent/opus#high")

  const xhighBigWorker: Record<string, unknown> = { agent: "worker-big", variant: "xhigh", prompt: "hardest refactor" }
  routeSubagentInput(state, xhighBigWorker)
  assert.equal(xhighBigWorker.model, "claude-agent/opus#xhigh")

  const hybridState = createRouterState({ provider: "google-hybrid" })
  const hybridSmall: Record<string, unknown> = { agent: "worker", prompt: "bug fix" }
  routeSubagentInput(hybridState, hybridSmall)
  assert.equal(hybridSmall.model, "google/gemini-helium#high")
  const hybridReviewer: Record<string, unknown> = { agent: "reviewer", prompt: "standard diff review" }
  const hr = routeSubagentInput(hybridState, hybridReviewer)
  assert.equal(hr.band, 2)
  assert.equal(hybridReviewer.model, "google/gemini-helium#high")
  const hybridEscalatedReviewer: Record<string, unknown> = { agent: "reviewer", band: 3, prompt: "security review" }
  const hre = routeSubagentInput(hybridState, hybridEscalatedReviewer)
  assert.equal(hre.band, 3)
  assert.equal(hybridEscalatedReviewer.model, "google-ai-plan/gemini-4-neon#high")
  const hybridBig: Record<string, unknown> = { agent: "worker-big", prompt: "multi-module feature" }
  routeSubagentInput(hybridState, hybridBig)
  assert.equal(hybridBig.model, "google-ai-plan/gemini-4-neon#high")

  const topWorker: Record<string, unknown> = { agent: "worker", band: 3, prompt: "takeover" }
  const r1 = routeSubagentInput(state, topWorker)
  assert.equal(r1.mutated, true)
  assert.equal(r1.band, 3)
  assert.equal(topWorker.model, "claude-agent/opus#medium")

  const xhighWorker: Record<string, unknown> = { agent: "worker", variant: "xhigh", prompt: "big change" }
  const r2 = routeSubagentInput(state, xhighWorker)
  assert.equal(r2.mutated, true)
  assert.equal(r2.band, 2)
  assert.equal(xhighWorker.model, "claude-agent/sonnet#xhigh")

  const docsReviewer: Record<string, unknown> = { agent: "reviewer", band: "1", prompt: "docs audit" }
  const r3 = routeSubagentInput(state, docsReviewer)
  assert.equal(r3.mutated, true)
  assert.equal(r3.band, 1)
  assert.equal(docsReviewer.model, "claude-agent/haiku#medium")

  const deepScout: Record<string, unknown> = { agent: "scout", band: 2, prompt: "disprove claim" }
  routeSubagentInput(state, deepScout)
  assert.equal(deepScout.model, "claude-agent/sonnet#high")
  assert.equal(formatModelSpec(resolveBandModel(state, 3, "high")!), "claude-agent/opus#high")

  const paddedBand: Record<string, unknown> = { agent: "reviewer", band: " 1 ", prompt: "docs" }
  const r4 = routeSubagentInput(state, paddedBand)
  assert.equal(r4.mutated, true)
  assert.equal(r4.band, 1)
  assert.equal(paddedBand.model, "claude-agent/haiku#medium")

  for (const bad of ["", 0, 4, 1.5, "high", "2x", true]) {
    const inp: Record<string, unknown> = { agent: "reviewer", band: bad, prompt: "docs" }
    const rb = routeSubagentInput(state, inp)
    assert.equal(rb.mutated, false)
    assert.equal(rb.blocked, true)
    assert.equal(rb.role, "reviewer")
    assert.match(rb.reason ?? "", /invalid band/)
    assert.equal(inp.model, undefined)
  }
})

test("preserves default behavior when no provider is configured and healthy", () => {
  const state = createRouterState()
  assert.equal(state.activeProfile, null)
  assert.deepEqual(state.fallbackOrder, [])
  assert.equal(resolveRoleModel(state, "runner"), null)
  const input: Record<string, unknown> = { agent: "runner", prompt: "test" }
  const res = routeSubagentInput(state, input)
  assert.equal(res.mutated, false)
  assert.equal(res.blocked, undefined)
  assert.equal(input.model, undefined)
})

test("hard allowlist never auto-appends unapproved profiles", () => {
  const onlyGooglePlan = createRouterState({ provider: "google-ai-plan" })
  assert.deepEqual(onlyGooglePlan.fallbackOrder, ["google-ai-plan"])

  const explicitList = createRouterState({
    provider: "claude-agent",
    fallbackOrder: "google-ai-plan, claude-agent, bogus-provider",
  })
  assert.deepEqual(explicitList.fallbackOrder, ["claude-agent", "google-ai-plan"])

  const fallbackOnly = createRouterState({ fallbackOrder: ["google-ai-plan"] })
  assert.equal(fallbackOnly.configuredProfile, null)
  assert.deepEqual(fallbackOnly.fallbackOrder, ["google-ai-plan"])
})

test("blocks subagent routing when all approved profiles are degraded", () => {
  const now = 500_000
  const state = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 60_000,
  })
  markDegraded(state, "claude-agent", now)
  assert.equal(state.activeProfile, "google-ai-plan")

  const next = markDegraded(state, "google-ai-plan", now + 10)
  assert.equal(next, null)
  assert.equal(state.activeProfile, null)
  assert.equal(nextHealthyProfile(state, now + 20), null)
  assert.equal(resolveRoleModel(state, "worker", now + 20), null)

  const input: Record<string, unknown> = { agent: "worker", prompt: "fix bug" }
  const routed = routeSubagentInput(state, input, now + 20)
  assert.equal(routed.mutated, false)
  assert.equal(routed.blocked, true)
  assert.match(routed.reason ?? "", /BLOCKED: no healthy approved provider in allowlist \[claude-agent, google-ai-plan\]/)
  assert.equal(input.model, undefined)

  // After cooldown expires, preferred profile recovers cleanly
  const recovered = routeSubagentInput(state, input, now + 60_011)
  assert.equal(recovered.mutated, true)
  assert.equal(recovered.profile, "claude-agent")
  assert.equal(state.activeProfile, "claude-agent")
  assert.equal(input.model, "claude-agent/sonnet#high")
})

test("preserves explicit input.model without overwriting", () => {
  const state = createRouterState({ provider: "google-ai-plan" })
  const input: Record<string, unknown> = {
    agent: "worker",
    model: "claude-agent/opus#high",
    prompt: "do work",
  }
  const res = routeSubagentInput(state, input)
  assert.equal(res.mutated, false)
  assert.equal(res.preserved, true)
  assert.equal(res.role, "worker")
  assert.equal(input.model, "claude-agent/opus#high")
})

test("never mutates model for an existing sessionID (pins worker mid-patch)", () => {
  const state = createRouterState({ provider: "google-ai-plan" })
  const input: Record<string, unknown> = {
    agent: "worker",
    sessionID: "ses_abc123",
    prompt: "continue patch",
  }
  const res = routeSubagentInput(state, input)
  assert.equal(res.mutated, false)
  assert.equal(res.pinnedSession, true)
  assert.equal(res.role, "worker")
  assert.equal(input.model, undefined)
})

test("preferred profile recovers after cooldown instead of staying stuck on lower-priority fallback", () => {
  const now = 2_000_000
  const state = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 30_000,
  })

  markDegraded(state, "claude-agent", now)
  assert.equal(state.activeProfile, "google-ai-plan")
  assert.equal(
    formatModelSpec(resolveRoleModel(state, "worker", now + 1000)!),
    "google-ai-plan/gemini-4-neon#medium",
  )

  // Cooldown expires: resolveRoleModel must recover to claude-agent
  const spec = resolveRoleModel(state, "worker", now + 30_001)
  assert.ok(spec)
  assert.equal(formatModelSpec(spec), "claude-agent/sonnet#high")
  assert.equal(state.activeProfile, "claude-agent")
})

test("applies configured profile and preserves Band 1/2/3 separation", () => {
  const state = createRouterState({ provider: "google-ai-plan" })
  assert.equal(state.activeProfile, "google-ai-plan")

  const leadSpec = resolveRoleModel(state, "lead")!
  const workerSpec = resolveRoleModel(state, "worker")!
  const runnerSpec = resolveRoleModel(state, "runner")!

  assert.equal(formatModelSpec(leadSpec), "google-ai-plan/gemini-4-neon#medium")
  assert.equal(formatModelSpec(workerSpec), "google-ai-plan/gemini-4-neon#medium")
  assert.equal(formatModelSpec(runnerSpec), "google-ai-plan/gemini-3.5-flash-lite#medium")

  // Subagent input gets Band-1 flash-lite, never lead's neon model
  const subInput: Record<string, unknown> = { agent: "scout", prompt: "find foo" }
  const res = routeSubagentInput(state, subInput)
  assert.equal(res.mutated, true)
  assert.equal(subInput.model, "google-ai-plan/gemini-3.5-flash-lite#low")
})

test("failover marks provider degraded and advances to next healthy profile with Band routing", () => {
  const now = 1_000_000
  const state = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan", "google", "openai"],
    cooldownMs: 60_000,
  })

  const next = markDegraded(state, "claude-agent", now)
  assert.equal(next, "google-ai-plan")
  assert.equal(state.activeProfile, "google-ai-plan")

  const runnerInput: Record<string, unknown> = { agent: "runner", prompt: "run gate" }
  const routed = routeSubagentInput(state, runnerInput, now + 1000)
  assert.equal(routed.mutated, true)
  assert.equal(runnerInput.model, "google-ai-plan/gemini-3.5-flash-lite#medium")

  // Degrading google-ai-plan also skips google-hybrid (which depends on google-ai-plan) and lands on google
  const state2 = createRouterState({
    provider: "google-ai-plan",
    fallbackOrder: ["google-ai-plan", "google-hybrid", "google"],
    cooldownMs: 60_000,
  })
  const next2 = markDegraded(state2, "google-ai-plan", now)
  assert.equal(next2, "google")
  assert.equal(formatModelSpec(resolveRoleModel(state2, "worker", now + 1)!), "google/gemini-helium#high")
  assert.equal(formatModelSpec(resolveRoleModel(state2, "scout", now + 1)!), "google/gemini-3.5-flash-lite#low")

  // After cooldown expires, degraded provider recovers
  const recovered = resolveRoleModel(state, "lead", now + 60_001)
  assert.ok(recovered)
})

test("detects quota, spend-limit, and 429 rate-limit errors", () => {
  assert.equal(isQuotaOrRateLimitError("HTTP 429 Too Many Requests"), true)
  assert.equal(isQuotaOrRateLimitError("status: 429"), true)
  assert.equal(isQuotaOrRateLimitError("429 rate limit reached"), true)
  assert.equal(isQuotaOrRateLimitError("You have reached your spend limit for this month"), true)
  assert.equal(isQuotaOrRateLimitError("RESOURCE_EXHAUSTED: quota exceeded"), true)
  assert.equal(isQuotaOrRateLimitError("rate_limit_error: retry after 30s"), true)
  assert.equal(isQuotaOrRateLimitError("error at src/foo.rs:429"), false)
  assert.equal(isQuotaOrRateLimitError("429 tests failed"), false)
  assert.equal(isQuotaOrRateLimitError("error[E0308]: mismatched types"), false)
  assert.equal(isQuotaOrRateLimitError("command failed with exit code 1"), false)
})

test("infers provider from error or model hint (string, object, or non-string)", () => {
  assert.equal(inferProviderFromError("429", null, "google-ai-plan/gemini-4-neon"), "google-ai-plan")
  assert.equal(
    inferProviderFromError("429", null, { providerID: "google", modelID: "gemini-helium" }),
    "google",
  )
  assert.equal(
    inferProviderFromError("429", null, { provider: "openai", id: "gpt-6.2-sol" }),
    "openai",
  )
  assert.equal(inferProviderFromError("429", "anthropic", 12345), "anthropic")
  assert.equal(inferProviderFromError("429", "claude-agent", {}), "claude-agent")
  assert.equal(inferProviderFromError("Anthropic spend limit reached", "claude-agent"), "claude-agent")
  assert.equal(inferProviderFromError("Gemini quota exceeded", "google"), "google")
  assert.equal(inferProviderFromError("OpenAI rate limit", null), "openai")
})

test("inferProfileFromModel extracts known profiles from string and object hints", () => {
  assert.equal(inferProfileFromModel("openai/gpt-6.3-astra#medium"), "openai")
  assert.equal(inferProfileFromModel("claude-agent/opus"), "claude-agent")
  assert.equal(inferProfileFromModel("google-ai-plan/gemini-4-neon#high"), "google-ai-plan")
  assert.equal(inferProfileFromModel({ providerID: "openai", modelID: "gpt-6.2-sol" }), "openai")
  assert.equal(inferProfileFromModel({ provider: "anthropic", id: "claude-sonnet-5-6" }), "anthropic")
  assert.equal(inferProfileFromModel({ modelID: "google/gemini-helium" }), "google")
  assert.equal(inferProfileFromModel("unknown-vendor/model"), null)
  assert.equal(inferProfileFromModel(null), null)
})

test("setDetectedProfile binds strict own-provider allowlist without overriding explicit config", () => {
  const auto = createRouterState()
  assert.equal(setDetectedProfile(auto, "openai"), true)
  assert.equal(auto.activeProfile, "openai")
  assert.deepEqual(auto.fallbackOrder, ["openai"])

  const workerInput: Record<string, unknown> = { agent: "worker", prompt: "implement" }
  const res = routeSubagentInput(auto, workerInput)
  assert.equal(res.mutated, true)
  assert.equal(res.profile, "openai")
  assert.equal(workerInput.model, "openai/gpt-6.2-sol#high")

  // Second detection does not overwrite once allowlist is bound
  assert.equal(setDetectedProfile(auto, "claude-agent"), false)
  assert.deepEqual(auto.fallbackOrder, ["openai"])

  // Degrading the auto-detected provider blocks instead of falling back to claude-agent
  markDegraded(auto, "openai", 1000)
  const blockedInput: Record<string, unknown> = { agent: "scout", prompt: "search" }
  const blocked = routeSubagentInput(auto, blockedInput, 1001)
  assert.equal(blocked.blocked, true)
  assert.match(blocked.reason ?? "", /allowlist \[openai\]/)
  assert.equal(blockedInput.model, undefined)

  // Explicit HARNESS_PROVIDER or HARNESS_FALLBACK_ORDER always wins over auto-detection
  const explicit = createRouterState({ provider: "anthropic" })
  assert.equal(setDetectedProfile(explicit, "openai"), false)
  assert.equal(explicit.activeProfile, "anthropic")
  assert.deepEqual(explicit.fallbackOrder, ["anthropic"])
})

test("createSessionRouterRegistry isolates auto-detected providers and degradation across sessions", () => {
  const reg = createSessionRouterRegistry()
  assert.equal(reg.hasExplicitConfig, false)

  // Session A binds OpenAI; Session B binds claude-agent independently
  assert.equal(reg.bindSessionModel("ses_A", "openai/gpt-6.3-astra#medium"), "openai")
  assert.equal(reg.bindSessionModel("ses_B", "claude-agent/opus#medium"), "claude-agent")

  const subA: Record<string, unknown> = { agent: "worker", prompt: "a" }
  const subB: Record<string, unknown> = { agent: "worker", prompt: "b" }
  routeSubagentInput(reg.forSession("ses_A"), subA)
  routeSubagentInput(reg.forSession("ses_B"), subB)
  assert.equal(subA.model, "openai/gpt-6.2-sol#high")
  assert.equal(subB.model, "claude-agent/sonnet#high")

  // Degrading Session A does not affect Session B
  markDegraded(reg.forSession("ses_A"), "openai", 1000)
  const blockedA = routeSubagentInput(reg.forSession("ses_A"), { agent: "scout", prompt: "x" }, 1001)
  const okB: Record<string, unknown> = { agent: "scout", prompt: "y" }
  const resB = routeSubagentInput(reg.forSession("ses_B"), okB, 1001)
  assert.equal(blockedA.blocked, true)
  assert.equal(resB.mutated, true)
  assert.equal(okB.model, "claude-agent/haiku#medium")

  // Missing / empty / "unknown" sessionID never binds or leaks into later sessions
  assert.equal(reg.bindSessionModel(undefined, "openai/gpt-6.3-astra"), null)
  assert.equal(reg.bindSessionModel("", "openai/gpt-6.3-astra"), null)
  assert.equal(reg.bindSessionModel("unknown", "openai/gpt-6.3-astra"), null)
  const freshC: Record<string, unknown> = { agent: "worker", prompt: "c" }
  assert.equal(routeSubagentInput(reg.forSession("unknown"), freshC).mutated, false)
  assert.equal(freshC.model, undefined)

  // Explicit config is shared across sessions and ignores auto-detection
  const explicitReg = createSessionRouterRegistry({ provider: "google-ai-plan" })
  assert.equal(explicitReg.hasExplicitConfig, true)
  assert.equal(explicitReg.bindSessionModel("ses_X", "openai/gpt-6.3-astra"), null)
  const subX: Record<string, unknown> = { agent: "runner", prompt: "x" }
  routeSubagentInput(explicitReg.forSession("ses_X"), subX)
  assert.equal(subX.model, "google-ai-plan/gemini-3.5-flash-lite#medium")
})

test("overrides same-provider explicit model drift while preserving cross-provider and band/variant escalations", () => {
  const state = createRouterState({ provider: "openai" })

  // runner/scout bumped to sol -> forced back to luna
  const runner: Record<string, unknown> = { agent: "runner", model: "openai/gpt-6.2-sol#high", prompt: "gate" }
  const rRun = routeSubagentInput(state, runner)
  assert.equal(rRun.mutated, true)
  assert.equal(rRun.overriddenFrom, "openai/gpt-6.2-sol#high")
  assert.equal(runner.model, "openai/gpt-6-luna#medium")

  const scout: Record<string, unknown> = { agent: "scout", model: "openai/gpt-6.2-sol#high", prompt: "lookup" }
  const rScout = routeSubagentInput(state, scout)
  assert.equal(rScout.mutated, true)
  assert.equal(rScout.overriddenFrom, "openai/gpt-6.2-sol#high")
  assert.equal(scout.model, "openai/gpt-6-luna#low")

  // worker/reviewer bumped to astra -> forced back to sol
  const worker: Record<string, unknown> = { agent: "worker", model: "openai/gpt-6.3-astra#high", prompt: "fix" }
  const rWork = routeSubagentInput(state, worker)
  assert.equal(rWork.mutated, true)
  assert.equal(rWork.overriddenFrom, "openai/gpt-6.3-astra#high")
  assert.equal(worker.model, "openai/gpt-6.2-sol#high")

  const reviewer: Record<string, unknown> = { agent: "reviewer", model: "openai/gpt-6.3-astra#medium", prompt: "diff" }
  const rRev = routeSubagentInput(state, reviewer)
  assert.equal(rRev.mutated, true)
  assert.equal(rRev.overriddenFrom, "openai/gpt-6.3-astra#medium")
  assert.equal(reviewer.model, "openai/gpt-6.2-sol#high")

  // Exact matching same-provider model reports preserved (no spurious override)
  const exact: Record<string, unknown> = { agent: "runner", model: "openai/gpt-6-luna#medium", prompt: "ok" }
  const rExact = routeSubagentInput(state, exact)
  assert.equal(rExact.mutated, false)
  assert.equal(rExact.preserved, true)
  assert.equal(rExact.overriddenFrom, undefined)

  // Legitimate escalation via band + variant works cleanly
  const escScout: Record<string, unknown> = { agent: "scout", band: 2, prompt: "disprove" }
  routeSubagentInput(state, escScout)
  assert.equal(escScout.model, "openai/gpt-6.2-sol#high")

  const escBig: Record<string, unknown> = { agent: "worker-big", variant: "xhigh", prompt: "sota" }
  routeSubagentInput(state, escBig)
  assert.equal(escBig.model, "openai/gpt-6.3-astra#xhigh")

  // Cross-provider explicit model is still preserved
  const cross: Record<string, unknown> = { agent: "worker", model: "claude-agent/opus#high", prompt: "explicit" }
  const rCross = routeSubagentInput(state, cross)
  assert.equal(rCross.mutated, false)
  assert.equal(rCross.preserved, true)
  assert.equal(cross.model, "claude-agent/opus#high")
})

test("enforces same-provider overrides across cooldown recovery, google-hybrid, and all-degraded states", () => {
  // Cooldown expiry: stale activeProfile (google-ai-plan) must not let claude-agent/opus bypass runner default
  const now = 1_000
  const fb = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 60_000,
  })
  markDegraded(fb, "claude-agent", now)
  assert.equal(fb.activeProfile, "google-ai-plan")
  const recovered: Record<string, unknown> = { agent: "runner", model: "claude-agent/opus#high", prompt: "after cooldown" }
  const rRec = routeSubagentInput(fb, recovered, now + 61_000)
  assert.equal(rRec.mutated, true)
  assert.equal(rRec.overriddenFrom, "claude-agent/opus#high")
  assert.equal(rRec.profile, "claude-agent")
  assert.equal(recovered.model, "claude-agent/haiku#medium")

  // google-hybrid: google-ai-plan/gemini-4-neon on runner is overridden to google/gemini-3.5-flash-lite
  const hybrid = createRouterState({ provider: "google-hybrid" })
  const hRun: Record<string, unknown> = { agent: "runner", model: "google-ai-plan/gemini-4-neon#high", prompt: "gate" }
  const rHyb = routeSubagentInput(hybrid, hRun)
  assert.equal(rHyb.mutated, true)
  assert.equal(rHyb.overriddenFrom, "google-ai-plan/gemini-4-neon#high")
  assert.equal(hRun.model, "google/gemini-3.5-flash-lite#medium")

  // All-degraded: same-provider explicit model is blocked instead of bypassing quota limit
  const deg = createRouterState({ provider: "openai", cooldownMs: 60_000 })
  markDegraded(deg, "openai", now)
  assert.equal(deg.activeProfile, null)
  const blocked = routeSubagentInput(deg, { agent: "runner", model: "openai/gpt-6.2-sol#high", prompt: "x" }, now + 10)
  assert.equal(blocked.blocked, true)

  // During failover: explicit model from DEGRADED primary is overridden to healthy fallback's Band 1 model
  const duringFb = createRouterState({
    provider: "claude-agent",
    fallbackOrder: ["claude-agent", "google-ai-plan"],
    cooldownMs: 60_000,
  })
  markDegraded(duringFb, "claude-agent", now)
  const degradedPrimary: Record<string, unknown> = { agent: "runner", model: "claude-agent/opus#high", prompt: "failover" }
  const rDuring = routeSubagentInput(duringFb, degradedPrimary, now + 10)
  assert.equal(rDuring.mutated, true)
  assert.equal(rDuring.overriddenFrom, "claude-agent/opus#high")
  assert.equal(rDuring.profile, "google-ai-plan")
  assert.equal(degradedPrimary.model, "google-ai-plan/gemini-3.5-flash-lite#medium")

  // While primary is healthy (or post-cooldown): explicit model from fallback profile is overridden to primary's Band 1
  const fallbackModel: Record<string, unknown> = { agent: "scout", model: "google-ai-plan/gemini-4-neon#high", prompt: "after" }
  const rFallback = routeSubagentInput(duringFb, fallbackModel, now + 61_000)
  assert.equal(rFallback.mutated, true)
  assert.equal(rFallback.overriddenFrom, "google-ai-plan/gemini-4-neon#high")
  assert.equal(rFallback.profile, "claude-agent")
  assert.equal(fallbackModel.model, "claude-agent/haiku#medium")

  // All-degraded across multiple profiles: explicit model from SECONDARY allowlisted profile is still blocked
  markDegraded(duringFb, "claude-agent", now + 70_000)
  markDegraded(duringFb, "google-ai-plan", now + 70_010)
  const blockedSecondary = routeSubagentInput(
    duringFb,
    { agent: "runner", model: "google-ai-plan/gemini-4-neon#high", prompt: "both down" },
    now + 70_020,
  )
  assert.equal(blockedSecondary.blocked, true)

  // Invalid band is rejected even with a cross-provider explicit model
  const badBand = routeSubagentInput(
    createRouterState({ provider: "openai" }),
    { agent: "worker", model: "claude-agent/opus#high", band: 99, prompt: "bad" },
  )
  assert.equal(badBand.blocked, true)
})

test("band 2-lite routes OpenAI to terra#high and falls back to Band 2 #medium elsewhere", () => {
  const openaiInput: Record<string, unknown> = { agent: "worker", band: "2-lite", prompt: "split files" }
  const openaiRes = routeSubagentInput(createRouterState({ provider: "openai" }), openaiInput)
  assert.equal(openaiRes.mutated, true)
  assert.equal(openaiRes.band, 2)
  assert.equal(openaiInput.model, "openai/gpt-6.1-terra#high")

  // Explicit variant override still wins
  const openaiMed: Record<string, unknown> = {
    agent: "worker",
    band: "2-lite",
    variant: "medium",
    prompt: "docs move",
  }
  routeSubagentInput(createRouterState({ provider: "openai" }), openaiMed)
  assert.equal(openaiMed.model, "openai/gpt-6.1-terra#medium")

  // Providers without a lite model fall back to normal Band 2 at #medium thinking
  const cases: Array<[string, string]> = [
    ["google", "google/gemini-helium#medium"],
    ["google-hybrid", "google/gemini-helium#medium"],
    ["google-ai-plan", "google-ai-plan/gemini-4-neon#medium"],
    ["anthropic", "anthropic/claude-sonnet-5-6#medium"],
    ["claude-agent", "claude-agent/sonnet#medium"],
  ]
  for (const [provider, expected] of cases) {
    const inp: Record<string, unknown> = { agent: "worker", band: "2-lite", prompt: "mechanical" }
    const res = routeSubagentInput(createRouterState({ provider }), inp)
    assert.equal(res.mutated, true, provider)
    assert.equal(res.band, 2, provider)
    assert.equal(inp.model, expected, provider)
  }
})

test("prompt-only dispatch uses the first-line band header; the explicit field wins", () => {
  const state = createRouterState({ provider: "openai" })
  const prompt = "band: 2-lite\nSplit files without changing behavior."
  const cases = [
    { prompt, expected: "openai/gpt-6.1-terra#high" },
    { prompt, band: 2, expected: "openai/gpt-6.2-sol#high" },
    { prompt: `Example:\n${prompt}`, expected: "openai/gpt-6.2-sol#high" },
    { prompt: "band: 2-lite work follows", expected: "openai/gpt-6.2-sol#high" },
    { prompt: "band: 3 (security)\r\nReview invariants.", expected: "openai/gpt-6.3-astra#medium" },
  ]
  for (const { expected, ...brief } of cases) {
    const routed = routeSubagentInput(state, { agent: "worker", ...brief })
    assert.equal(routed.model, expected, JSON.stringify(brief))
  }
  assert.equal(routeSubagentInput(state, { agent: "worker", prompt, band: 99 }).blocked, true)
  assert.equal(routeSubagentInput(state, { agent: "worker", prompt, sessionID: "existing" }).pinnedSession, true)
})
