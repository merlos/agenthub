import { version } from "../package.json";
import type { AgenthubApi } from "./api";
import type { Application, ApplicationStats, CredentialStorageStatus, DashboardStats, Provider, ProviderStats, ProviderStatus, RequestStat, SettingsValues, TokenBucket } from "./types";
import { connectionProviders } from "./providerModels";

const copy = <T>(value: T): T => structuredClone(value);
const isoDay = (date: Date) => date.toISOString().slice(0, 10);
const day = (offset: number) => { const value = new Date(); value.setUTCHours(12, 0, 0, 0); value.setUTCDate(value.getUTCDate() + offset); return isoDay(value); };

export function createDemoApi(onboarding = false): AgenthubApi {
  let providers: Provider[] = onboarding ? [] : [
    { id: "demo-openai", name: "OpenAI", kind: "openai", prefix: "oai", baseUrl: "https://api.openai.com/v1", defaultModel: "gpt-5-mini", isDefault: true, hasSecret: true },
    { id: "demo-anthropic", name: "Anthropic", kind: "anthropic", prefix: "ant", baseUrl: "https://api.anthropic.com/v1", defaultModel: "claude-sonnet-4-5", isDefault: false, hasSecret: true },
    { id: "demo-ollama", name: "Ollama", kind: "ollama", prefix: "ollama", baseUrl: "http://localhost:11434/v1", defaultModel: "qwen3:8b", isDefault: false, hasSecret: false },
  ];

  let credentialStorage: CredentialStorageStatus = { backend: "osKeyring", state: onboarding ? "unknown" : "available", readVerified: !onboarding, writeVerified: !onboarding, checkedAt: onboarding ? null : new Date().toISOString(), detail: null, vaultExists: false };
  const keyringKeys = new Set(providers.filter(provider => provider.hasSecret).map(provider => provider.id));
  const vaultKeys = new Set<string>();
  const statuses = new Map<string, ProviderStatus>();
  if (!onboarding) {
    statuses.set("demo-openai", { providerId: "demo-openai", state: "passed", checkedAt: new Date().toISOString(), httpStatus: null, detail: null });
    statuses.set("demo-ollama", { providerId: "demo-ollama", state: "failed", checkedAt: new Date().toISOString(), httpStatus: null, detail: "Could not connect to the provider. Check the base URL, network, and provider service." });
  }

  let applications: Application[] = onboarding ? [] : [
    { id: "demo-opencode", name: "OpenCode", port: 43100, apiKey: "ah_demo_opencode_not_a_real_key", providerId: null, enabled: true, modelAccess: "defaultOnly", allowedModels: [], providers: [{ providerId: "demo-openai", modelAccess: "defaultOnly", allowedModels: [] }, { providerId: "demo-anthropic", modelAccess: "defaultOnly", allowedModels: [] }] },
    { id: "demo-cursor", name: "Cursor", port: 43101, apiKey: "ah_demo_cursor_not_a_real_key", providerId: "demo-anthropic", enabled: true, modelAccess: "selected", allowedModels: ["claude-sonnet-4-5", "claude-haiku-4-5"], providers: [{ providerId: "demo-anthropic", modelAccess: "selected", allowedModels: ["claude-sonnet-4-5", "claude-haiku-4-5"] }] },
    { id: "demo-continue", name: "Continue", port: 43102, apiKey: "ah_demo_continue_not_a_real_key", providerId: "demo-ollama", enabled: false, modelAccess: "all", allowedModels: [], providers: [{ providerId: "demo-ollama", modelAccess: "all", allowedModels: [] }] },
  ];

  const requestTemplates = [
    ["OpenCode", "OpenAI", "gpt-5-mini", "/chat/completions", "text", 200, 1840, 622, 1280],
    ["Cursor", "Anthropic", "claude-sonnet-4-5", "/chat/completions", "text", 200, 3210, 945, 2140],
    ["OpenCode", "OpenAI", "text-embedding-3-small", "/embeddings", "embedding", 200, 768, 0, 186],
    ["Cursor", "Anthropic", "claude-haiku-4-5", "/chat/completions", "text", 429, 920, 0, 412],
    ["OpenCode", "OpenAI", "gpt-5-mini", "/responses", "text", 200, 1442, 511, 970],
  ] as const;

  const recent: RequestStat[] = requestTemplates.map((item, index) => ({
    id: index + 1, application: item[0], provider: item[1], model: item[2], endpoint: item[3], modality: item[4], status: item[5],
    publicModel: `${item[1] === "OpenAI" ? "oai" : "ant"}/${item[2]}`,
    tokensIn: item[6], tokensOut: item[7], accumulatedTokensIn: 184_320 - index * 8_100, accumulatedTokensOut: 72_840 - index * 3_240,
    durationMs: item[8], requestBytes: 2_400 + index * 310, responseBytes: 4_800 + index * 720,
    errorType: item[5] >= 400 ? "rate_limit" : null, createdAt: `${day(-index)}T${String(14 - index).padStart(2, "0")}:24:00Z`,
  }));

  const dailyTraffic = Array.from({ length: 30 }, (_, index) => ({ day: day(index - 29), requests: 42 + ((index * 37) % 96) }));
  const summary = (requests: number, tokensIn: number, tokensOut: number, speed: number) => ({ requests, tokensIn, tokensOut, totalTokens: tokensIn + tokensOut, averageTokens: Math.round((tokensIn + tokensOut) / requests), averageTokensPerSecond: speed });
  const tokenBucket = (date: string, index: number): TokenBucket => ({ date, ...summary(30 + index % 17, 18_000 + (index * 791) % 16_000, 7_000 + (index * 433) % 9_000, 31 + index % 13) });
  const providerNames: Record<string, string> = { "demo-openai": "OpenAI", "demo-anthropic": "Anthropic", "demo-ollama": "Ollama" };
  const billingDays: Record<string, number> = { "demo-openai": 1, "demo-anthropic": 15, "demo-ollama": 1 };
  const billingDate = (year: number, month: number, requestedDay: number) => new Date(Date.UTC(year, month, Math.min(requestedDay, new Date(Date.UTC(year, month + 1, 0)).getUTCDate())));

  const buildProviderStats = (id: string): ProviderStats => {
    const billingStartDay = billingDays[id] ?? 1;
    const today = new Date();
    let start = billingDate(today.getUTCFullYear(), today.getUTCMonth(), billingStartDay);
    if (today < start) start = billingDate(today.getUTCFullYear(), today.getUTCMonth() - 1, billingStartDay);
    const end = billingDate(start.getUTCFullYear(), start.getUTCMonth() + 1, billingStartDay); end.setUTCDate(end.getUTCDate() - 1);
    return {
      providerId: id, providerName: providerNames[id] ?? "Demo provider", billingStartDay, periodStart: isoDay(start), periodEnd: isoDay(end),
      current: onboarding ? emptySummary : summary(1_284, 1_842_650, 728_420, 38.7), historical: onboarding ? emptySummary : summary(8_946, 12_482_940, 5_106_380, 36.2),
      daily: onboarding ? [] : Array.from({ length: 30 }, (_, index) => tokenBucket(day(index - 29), index)),
      monthly: onboarding ? [] : Array.from({ length: 12 }, (_, index) => { const date = new Date(Date.UTC(today.getUTCFullYear(), today.getUTCMonth() - 11 + index, 1)); return tokenBucket(isoDay(date).slice(0, 7), index * 11); }),
    };
  };

  const buildApplicationStats = (id: string): ApplicationStats => {
    const application = applications.find(item => item.id === id);
    const today = new Date();
    const providersUsed = id === "demo-cursor" ? [{ id: "demo-anthropic", name: "Anthropic" }] : [
      { id: "demo-openai", name: "OpenAI" }, { id: "demo-anthropic", name: "Anthropic" },
    ];
    const historical = onboarding ? emptySummary : summary(2_416, 3_842_650, 1_428_420, 37.4);
    return {
      applicationId: id, applicationName: application?.name ?? "Demo application", historical,
      providers: onboarding ? [] : providersUsed.map((provider, index) => ({ providerId: provider.id, providerName: provider.name, ...summary(1_400 - index * 384, 2_400_000 - index * 960_000, 920_000 - index * 412_000, 40.2 - index * 6.8) })),
      daily: onboarding ? [] : Array.from({ length: 30 }, (_, index) => tokenBucket(day(index - 29), index)),
      monthly: onboarding ? [] : Array.from({ length: 12 }, (_, index) => { const date = new Date(Date.UTC(today.getUTCFullYear(), today.getUTCMonth() - 11 + index, 1)); return tokenBucket(isoDay(date).slice(0, 7), index * 11); }),
    };
  };

  const activeSettings: SettingsValues = { portStart: 43100, portEnd: 43999, requestTimeoutSeconds: 1800, logConversations: false, autoCheckAvailability: true, conversationLogDirectory: null, conversationRetentionDays: 30, conversationMaxFileMb: 500, requestMetadataDays: 90 };
  let savedSettings = copy(activeSettings);
  let settingsRevision = 0;
  const settingsSnapshot = () => ({ configPath: "~/.config/agenthub-demo/config.toml", profileId: "default", savedDataDirectory: "~/.agenthub-demo", defaultConversationLogPath: "~/.agenthub-demo/conversations", statisticsDirectory: "~/.agenthub-demo", active: copy(activeSettings), saved: copy(savedSettings), revision: String(settingsRevision) });
  const emptySummary = { requests: 0, tokensIn: 0, tokensOut: 0, totalTokens: 0, averageTokens: 0, averageTokensPerSecond: 0 };
  const dashboard: DashboardStats = onboarding ? {
    requests: 0, successRate: 0, tokensIn: 0, tokensOut: 0, averageDurationMs: 0, p95DurationMs: 0, providerTokens: [], daily: [], recent: [],
  } : {
    requests: 8_946, successRate: 98.7, tokensIn: 12_482_940, tokensOut: 5_106_380, averageDurationMs: 1_240, p95DurationMs: 3_860,
    providerTokens: [
      { provider: "OpenAI", tokensIn: 7_240_000, tokensOut: 2_980_000, averageTokensPerSecond: 42.4 },
      { provider: "Anthropic", tokensIn: 4_610_000, tokensOut: 1_940_000, averageTokensPerSecond: 34.8 },
      { provider: "Ollama", tokensIn: 632_940, tokensOut: 186_380, averageTokensPerSecond: 18.2 },
    ], daily: dailyTraffic, recent,
  };

  return {
    async version() { return version; },
    async credentialStorageStatus() { return copy(credentialStorage); },
    async verifyOsKeyring() { credentialStorage = { ...credentialStorage, state: "available", readVerified: true, writeVerified: true, checkedAt: new Date().toISOString() }; return copy(credentialStorage); },
    async createLocalVault(password, reset) { if (!password) throw new Error("A vault password is required."); if (credentialStorage.vaultExists && !reset) throw new Error("A vault already exists."); vaultKeys.clear(); credentialStorage = { ...credentialStorage, backend: "localVault", state: "available", vaultExists: true, readVerified: true, writeVerified: true }; return copy(credentialStorage); },
    async unlockLocalVault(password) { if (!password || !credentialStorage.vaultExists) throw new Error("Could not unlock the vault."); credentialStorage = { ...credentialStorage, backend: "localVault", state: "available", readVerified: true, writeVerified: true }; return copy(credentialStorage); },
    async lockLocalVault() { credentialStorage = { ...credentialStorage, state: "locked", readVerified: false, writeVerified: false }; return copy(credentialStorage); },
    async selectOsKeyring() { credentialStorage = { ...credentialStorage, backend: "osKeyring", state: "unknown", readVerified: false, writeVerified: false }; return copy(credentialStorage); },
    async providers() { const keys = credentialStorage.backend === "localVault" ? vaultKeys : keyringKeys; return copy(providers.map(p => ({ ...p, hasSecret: credentialStorage.state !== "locked" && keys.has(p.id), credentialState: credentialStorage.state === "locked" ? "inaccessible" as const : keys.has(p.id) ? "available" as const : "missing" as const }))); },
    async saveProvider(provider) {
      if (providers.some(item => item.id !== provider.id && item.prefix.toLowerCase() === provider.prefix.toLowerCase())) throw new Error("This prefix is already used by another provider");
      const saved: Provider = { ...provider, id: provider.id || `demo-provider-${providers.length + 1}`, isDefault: providers.length === 0 || provider.isDefault, hasSecret: Boolean(provider.apiKey) || (credentialStorage.backend === "localVault" ? vaultKeys : keyringKeys).has(provider.id) };
      if (provider.apiKey) {
        if (credentialStorage.state === "locked") throw new Error("Credential storage is locked.");
        (credentialStorage.backend === "localVault" ? vaultKeys : keyringKeys).add(saved.id);
        credentialStorage = { ...credentialStorage, state: "available", writeVerified: true, checkedAt: new Date().toISOString() };
        window.dispatchEvent(new Event("credential-status-changed"));
      }
      delete (saved as Provider & { apiKey?: string }).apiKey;
      providers = [...providers.filter(item => item.id !== saved.id), saved]; providerNames[saved.id] = saved.name; statuses.delete(saved.id); return copy(saved);
    },
    async providerModels(provider) { return provider.kind === "anthropic" ? ["claude-sonnet-4-5", "claude-haiku-4-5"] : provider.kind === "ollama" ? ["qwen3:8b", "gemma3:12b"] : ["gpt-5-mini", "gpt-5", "text-embedding-3-small"]; },
    async providerStatuses() { return copy([...statuses.values()]); },
    async checkProviderStatus(id) {
      if (!providers.some(provider => provider.id === id)) throw new Error("The provider no longer exists.");
      const status: ProviderStatus = { providerId: id, state: "passed", checkedAt: new Date().toISOString(), httpStatus: null, detail: null };
      statuses.set(id, status); return copy(status);
    },
    async deleteProvider(id) { statuses.delete(id); providers = providers.filter(provider => provider.id !== id); if (providers.length && !providers.some(provider => provider.isDefault)) providers[0].isDefault = true; },
    async setDefaultProvider(id) { providers = providers.map(provider => ({ ...provider, isDefault: provider.id === id })); },
    async applications() { return copy(applications); },
    async saveApplication(application) {
      const existing = applications.find(item => item.id === application.id);
      const saved: Application = { id: application.id || `demo-app-${applications.length + 1}`, name: application.name, port: application.port ?? existing?.port ?? 43100 + applications.length, apiKey: application.apiKey ?? existing?.apiKey ?? "ah_demo_not_a_real_key", providerId: application.providerId ?? null, enabled: application.enabled ?? true, modelAccess: application.modelAccess ?? "defaultOnly", allowedModels: application.allowedModels ?? [], providers: application.providers ?? connectionProviders(application) };
      applications = [...applications.filter(item => item.id !== saved.id), saved]; return copy(saved);
    },
    async deleteApplication(id) { applications = applications.filter(application => application.id !== id); },
    async regenerateKey(id) { const application = applications.find(item => item.id === id)!; return this.saveApplication({ ...application, apiKey: "ah_demo_regenerated_not_a_real_key" }); },
    async applicationStats(id) { return copy(buildApplicationStats(id)); },
    async stats() { return copy(dashboard); },
    async providerUsage() { return providers.map((provider, index) => ({ providerId: provider.id, totalTokens: onboarding ? 0 : 8_200_000 - index * 2_430_000, monthTokens: onboarding ? 0 : 1_940_000 - index * 510_000, periodStart: day(-29), periodEnd: day(0) })); },
    async providerStats(id) { return copy(buildProviderStats(id)); },
    async setProviderBillingStartDay(id, value) { billingDays[id] = value; },
    async settings() { return settingsSnapshot(); },
    async saveSettings(revision, settings) { if (revision !== String(settingsRevision)) throw new Error("Configuration changed outside Settings. Reload before saving."); savedSettings = copy(settings); settingsRevision++; return settingsSnapshot(); },
    async chooseDirectory() { return "~/agenthub-demo-conversations"; },
  };
}

export const demoApi = createDemoApi();
