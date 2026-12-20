export type RoleName =
  | "lead"
  | "worker"
  | "worker-big"
  | "reviewer"
  | "runner"
  | "scout"

export type BandLevel = 1 | 2 | 3

export type ProfileName =
  | "claude-agent"
  | "google-ai-plan"
  | "google-hybrid"
  | "google"
  | "anthropic"
  | "openai"

export type ModelSpec = {
  providerID: string
  id: string
  variant?: string
}

export const ROLE_NAMES: readonly RoleName[] = [
  "lead",
  "worker",
  "worker-big",
  "reviewer",
  "runner",
  "scout",
]

export const DEFAULT_FALLBACK_ORDER: readonly ProfileName[] = [
  "claude-agent",
  "google-ai-plan",
  "google-hybrid",
  "google",
  "anthropic",
  "openai",
]

export const DEFAULT_DEGRADED_COOLDOWN_MS = 15 * 60 * 1000

const m = (providerID: string, id: string, variant?: string): ModelSpec =>
  variant ? { providerID, id, variant } : { providerID, id }

export const BAND_TIERS: Record<ProfileName, Record<BandLevel, ModelSpec>> = {
  "claude-agent": {
    1: m("claude-agent", "haiku", "medium"),
    2: m("claude-agent", "sonnet", "high"),
    3: m("claude-agent", "opus", "medium"),
  },
  "google-ai-plan": {
    1: m("google-ai-plan", "gemini-3.5-flash-lite", "medium"),
    2: m("google-ai-plan", "gemini-4-neon", "medium"),
    3: m("google-ai-plan", "gemini-4-neon", "high"),
  },
  "google-hybrid": {
    1: m("google", "gemini-3.5-flash-lite", "medium"),
    2: m("google", "gemini-helium", "high"),
    3: m("google-ai-plan", "gemini-4-neon", "high"),
  },
  google: {
    1: m("google", "gemini-3.5-flash-lite", "medium"),
    2: m("google", "gemini-helium", "high"),
    3: m("google", "gemini-helium", "high"),
  },
  anthropic: {
    1: m("anthropic", "claude-haiku-5-5", "medium"),
    2: m("anthropic", "claude-sonnet-5-5", "high"),
    3: m("anthropic", "claude-opus-5-5", "medium"),
  },
  openai: {
    1: m("openai", "gpt-6-luna", "medium"),
    2: m("openai", "gpt-6.2-sol", "high"),
    3: m("openai", "gpt-6.3-astra", "medium"),
  },
}

export const ROLE_DEFAULT_BAND: Record<RoleName, BandLevel> = {
  lead: 3,
  reviewer: 2,
  "worker-big": 3,
  worker: 2,
  runner: 1,
  scout: 1,
}

export const BAND_PROFILES: Record<ProfileName, Record<RoleName, ModelSpec>> = {
  "claude-agent": {
    lead: m("claude-agent", "opus", "medium"),
    reviewer: m("claude-agent", "sonnet", "high"),
    "worker-big": m("claude-agent", "opus", "high"),
    worker: m("claude-agent", "sonnet", "high"),
    runner: m("claude-agent", "haiku", "medium"),
    scout: m("claude-agent", "haiku", "medium"),
  },
  "google-ai-plan": {
    lead: m("google-ai-plan", "gemini-4-neon", "medium"),
    reviewer: m("google-ai-plan", "gemini-4-neon", "medium"),
    "worker-big": m("google-ai-plan", "gemini-4-neon", "high"),
    worker: m("google-ai-plan", "gemini-4-neon", "medium"),
    runner: m("google-ai-plan", "gemini-3.5-flash-lite", "medium"),
    scout: m("google-ai-plan", "gemini-3.5-flash-lite", "low"),
  },
  "google-hybrid": {
    lead: m("google-ai-plan", "gemini-4-neon", "medium"),
    reviewer: m("google", "gemini-helium", "high"),
    "worker-big": m("google-ai-plan", "gemini-4-neon", "high"),
    worker: m("google", "gemini-helium", "high"),
    runner: m("google", "gemini-3.5-flash-lite", "medium"),
    scout: m("google", "gemini-3.5-flash-lite", "low"),
  },
  google: {
    lead: m("google", "gemini-helium", "medium"),
    reviewer: m("google", "gemini-helium", "high"),
    "worker-big": m("google", "gemini-helium", "high"),
    worker: m("google", "gemini-helium", "high"),
    runner: m("google", "gemini-3.5-flash-lite", "medium"),
    scout: m("google", "gemini-3.5-flash-lite", "low"),
  },
  anthropic: {
    lead: m("anthropic", "claude-opus-5-5", "medium"),
    reviewer: m("anthropic", "claude-sonnet-5-5", "high"),
    "worker-big": m("anthropic", "claude-opus-5-5", "high"),
    worker: m("anthropic", "claude-sonnet-5-5", "high"),
    runner: m("anthropic", "claude-haiku-5-5", "medium"),
    scout: m("anthropic", "claude-haiku-5-5", "medium"),
  },
  openai: {
    lead: m("openai", "gpt-6.3-astra", "medium"),
    reviewer: m("openai", "gpt-6.2-sol", "high"),
    "worker-big": m("openai", "gpt-6.3-astra", "high"),
    worker: m("openai", "gpt-6.2-sol", "high"),
    runner: m("openai", "gpt-6-luna", "medium"),
    scout: m("openai", "gpt-6-luna", "low"),
  },
}

export const isProfileName = (value: string): value is ProfileName =>
  Object.prototype.hasOwnProperty.call(BAND_PROFILES, value)

export const isRoleName = (value: string): value is RoleName =>
  (ROLE_NAMES as readonly string[]).includes(value)

export const parseBandLevel = (raw: unknown): BandLevel | null => {
  if (raw === 1) return 1
  if (raw === 2) return 2
  if (raw === 3) return 3
  if (typeof raw === "string") {
    const trimmed = raw.trim()
    if (trimmed === "1") return 1
    if (trimmed === "2") return 2
    if (trimmed === "3") return 3
  }
  return null
}

export const formatModelSpec = (spec: ModelSpec): string =>
  spec.variant ? `${spec.providerID}/${spec.id}#${spec.variant}` : `${spec.providerID}/${spec.id}`

const QUOTA_ERROR_RE =
  /(?:(?:http[/\s]*\d(?:\.\d)?\s+|status[\s:=]+|code[\s:=]+|error[\s:=]+)429\b|\b429\s+(?:too many|rate|quota|resource|error)|rate[_\s-]*limit|quota[_\s-]*(?:exceeded|exhausted|limit)|spend[_\s-]*limit|usage[_\s-]*limit|credit[_\s-]*(?:exhausted|limit|balance)|billing[_\s-]*(?:limit|hard)|insufficient[_\s-]*quota|too many requests|resource_exhausted|overloaded_error)/i

export const isQuotaOrRateLimitError = (message: string): boolean =>
  typeof message === "string" && QUOTA_ERROR_RE.test(message)

export type RouterState = {
  configuredProfile: ProfileName | null
  activeProfile: ProfileName | null
  fallbackOrder: ProfileName[]
  degradedUntil: Record<string, number>
  cooldownMs: number
}

export type RouterOptions = {
  provider?: string | null
  fallbackOrder?: readonly string[] | string | null
  cooldownMs?: number
}

const parseFallbackOrder = (
  raw: RouterOptions["fallbackOrder"],
  configured: ProfileName | null,
): ProfileName[] => {
  const list: ProfileName[] = []
  const push = (name: string) => {
    const trimmed = name.trim()
    if (isProfileName(trimmed) && !list.includes(trimmed)) list.push(trimmed)
  }
  if (configured) push(configured)
  if (typeof raw === "string") {
    for (const item of raw.split(",")) push(item)
  } else if (Array.isArray(raw)) {
    for (const item of raw) if (typeof item === "string") push(item)
  }
  return list
}

export const createRouterState = (opts: RouterOptions = {}): RouterState => {
  const rawProvider = opts.provider?.trim() ?? ""
  const configuredProfile = isProfileName(rawProvider) ? rawProvider : null
  return {
    configuredProfile,
    activeProfile: configuredProfile,
    fallbackOrder: parseFallbackOrder(opts.fallbackOrder, configuredProfile),
    degradedUntil: {},
    cooldownMs: opts.cooldownMs ?? DEFAULT_DEGRADED_COOLDOWN_MS,
  }
}

const profileUsesProvider = (profile: ProfileName, providerID: string): boolean => {
  if (profile === providerID) return true
  const roles = Object.values(BAND_PROFILES[profile])
  const tiers = Object.values(BAND_TIERS[profile])
  return roles.some((spec) => spec.providerID === providerID) || tiers.some((spec) => spec.providerID === providerID)
}

export const isProfileHealthy = (
  state: RouterState,
  profile: ProfileName,
  nowMs = Date.now(),
): boolean => {
  const profileExpiry = state.degradedUntil[profile]
  if (typeof profileExpiry === "number" && profileExpiry > nowMs) return false
  for (const [key, expiry] of Object.entries(state.degradedUntil)) {
    if (expiry <= nowMs) continue
    if (profileUsesProvider(profile, key)) return false
  }
  return true
}

export const nextHealthyProfile = (
  state: RouterState,
  nowMs = Date.now(),
): ProfileName | null => {
  for (const profile of state.fallbackOrder) {
    if (isProfileHealthy(state, profile, nowMs)) return profile
  }
  return null
}

// Marks a provider or profile degraded and advances activeProfile to the next healthy profile.
export const markDegraded = (
  state: RouterState,
  providerOrProfile: string,
  nowMs = Date.now(),
): ProfileName | null => {
  const key = providerOrProfile.trim()
  if (key) {
    state.degradedUntil[key] = nowMs + state.cooldownMs
  }
  const next = nextHealthyProfile(state, nowMs)
  state.activeProfile = next
  return next
}

// Resolves the Band-appropriate model for a role under the highest-priority healthy profile
// in the configured allowlist, recovering to preferred profiles once cooldown expires.
// Returns null when no profile override/failover is active or when all approved profiles are degraded.
export const resolveRoleModel = (
  state: RouterState,
  role: string,
  nowMs = Date.now(),
): ModelSpec | null => {
  if (!isRoleName(role)) return null
  const hasDegraded = Object.values(state.degradedUntil).some((expiry) => expiry > nowMs)
  if (!state.configuredProfile && !state.activeProfile && !hasDegraded) return null
  if (state.fallbackOrder.length === 0) return null

  const profile = nextHealthyProfile(state, nowMs)
  state.activeProfile = profile
  if (!profile) return null
  return BAND_PROFILES[profile][role]
}

// Resolves a specific Band 1/2/3 model (with optional effort variant override)
// so a single role (worker, reviewer, scout) can scale up or down after grouping.
export const resolveBandModel = (
  state: RouterState,
  band: BandLevel,
  variant?: string,
  nowMs = Date.now(),
): ModelSpec | null => {
  const hasDegraded = Object.values(state.degradedUntil).some((expiry) => expiry > nowMs)
  if (!state.configuredProfile && !state.activeProfile && !hasDegraded) return null
  if (state.fallbackOrder.length === 0) return null

  const profile = nextHealthyProfile(state, nowMs)
  state.activeProfile = profile
  if (!profile) return null
  const base = BAND_TIERS[profile][band]
  return variant ? { providerID: base.providerID, id: base.id, variant } : base
}

export type RouteSubagentResult = {
  mutated: boolean
  model?: string
  role?: RoleName
  band?: BandLevel
  profile?: ProfileName
  preserved?: boolean
  pinnedSession?: boolean
  blocked?: boolean
  reason?: string
}

// Routes subagent tool inputs to the active healthy profile's Band-appropriate model.
// Honors explicit input.band (1|2|3) and input.variant when choosing tier after grouping.
// Never overwrites an explicit input.model, never switches an existing session mid-patch,
// and blocks instead of falling back to an unapproved provider when all allowlisted profiles are degraded.
export const routeSubagentInput = (
  state: RouterState,
  input: Record<string, unknown> | null | undefined,
  nowMs = Date.now(),
): RouteSubagentResult => {
  if (!input || typeof input !== "object") return { mutated: false }
  const rawRole =
    typeof input.agent === "string"
      ? input.agent
      : typeof input.subagent === "string"
        ? input.subagent
        : typeof input.subagent_type === "string"
          ? input.subagent_type
          : null
  const validRole = rawRole && isRoleName(rawRole) ? rawRole : undefined

  if (typeof input.sessionID === "string" && input.sessionID.trim().length > 0) {
    return { mutated: false, pinnedSession: true, ...(validRole ? { role: validRole } : {}) }
  }
  if (typeof input.model === "string" && input.model.trim().length > 0) {
    return { mutated: false, preserved: true, ...(validRole ? { role: validRole } : {}) }
  }
  if (!validRole) return { mutated: false }

  const hasBandField = input.band !== undefined && input.band !== null
  const explicitBand = parseBandLevel(input.band)
  if (hasBandField && explicitBand === null) {
    return {
      mutated: false,
      blocked: true,
      role: validRole,
      reason: `BLOCKED: invalid band '${String(input.band)}' (expected 1, 2, or 3)`,
    }
  }
  const variant =
    typeof input.variant === "string" && input.variant.trim().length > 0
      ? input.variant.trim()
      : undefined
  const spec = explicitBand
    ? resolveBandModel(state, explicitBand, variant, nowMs)
    : (() => {
        const base = resolveRoleModel(state, validRole, nowMs)
        return base && variant ? { providerID: base.providerID, id: base.id, variant } : base
      })()
  if (!spec || !state.activeProfile) {
    const hasDegraded = Object.values(state.degradedUntil).some((expiry) => expiry > nowMs)
    if (state.fallbackOrder.length > 0 && (state.configuredProfile !== null || hasDegraded)) {
      return {
        mutated: false,
        blocked: true,
        reason: `BLOCKED: no healthy approved provider in allowlist [${state.fallbackOrder.join(", ")}]`,
        role: validRole,
      }
    }
    return { mutated: false }
  }

  const formatted = formatModelSpec(spec)
  input.model = formatted
  return {
    mutated: true,
    model: formatted,
    role: validRole,
    band: explicitBand ?? ROLE_DEFAULT_BAND[validRole],
    profile: state.activeProfile,
  }
}

// Infers which provider/profile failed from an error message or model reference.
export const inferProviderFromError = (
  message: string,
  currentProfile: ProfileName | null,
  modelHint?: unknown,
): string => {
  if (typeof modelHint === "string" && modelHint.includes("/")) {
    return modelHint.split("/")[0]
  }
  if (modelHint && typeof modelHint === "object") {
    const obj = modelHint as Record<string, unknown>
    if (typeof obj.providerID === "string" && obj.providerID.length > 0) {
      return obj.providerID
    }
    if (typeof obj.provider === "string" && obj.provider.length > 0) {
      return obj.provider
    }
    if (typeof obj.id === "string" && obj.id.includes("/")) {
      return obj.id.split("/")[0]
    }
  }
  const lower = message.toLowerCase()
  if (lower.includes("claude-agent")) return "claude-agent"
  if (lower.includes("google-ai-plan")) return "google-ai-plan"
  if (lower.includes("anthropic") || lower.includes("claude")) return currentProfile === "anthropic" ? "anthropic" : "claude-agent"
  if (lower.includes("gemini") || lower.includes("google")) return currentProfile === "google" ? "google" : "google-ai-plan"
  if (lower.includes("openai") || lower.includes("gpt-")) return "openai"
  return currentProfile ?? "claude-agent"
}
