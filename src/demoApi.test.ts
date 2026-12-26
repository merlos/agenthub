import { describe, expect, it, vi } from "vitest";
import { version } from "../package.json";
import { createDemoApi, demoApi } from "./demoApi";
import type { Provider } from "./types";

describe("demo api", () => {
  it("models explicit credential storage and locking without saving passwords", async () => {
    const api = createDemoApi();
    expect(await api.credentialStorageStatus()).toMatchObject({ backend: "osKeyring", state: "available" });
    await api.verifyOsKeyring();
    await expect(api.createLocalVault("", false)).rejects.toThrow("password");
    await expect(api.unlockLocalVault("")).rejects.toThrow("unlock");
    await api.createLocalVault("test", false);
    expect((await api.providers())[0]).toMatchObject({ hasSecret: false, credentialState: "missing" });
    await expect(api.createLocalVault("test", false)).rejects.toThrow("already exists");
    await api.saveProvider({ ...(await api.providers())[0], apiKey: "fake" });
    await api.saveProvider((await api.providers()).find(provider => provider.id === "demo-openai")!);
    expect((await api.providers()).find(provider => provider.id === "demo-openai")).toMatchObject({ hasSecret: true, credentialState: "available" });
    await api.lockLocalVault();
    expect((await api.providers())[0].credentialState).toBe("inaccessible");
    await expect(api.saveProvider({ ...(await api.providers())[0], apiKey: "fake" })).rejects.toThrow("locked");
    await api.unlockLocalVault("test");
    await api.selectOsKeyring();
    expect((await api.providers())[0].hasSecret).toBe(true);
    await api.createLocalVault("new", true);
    expect((await api.providers())[0].hasSecret).toBe(false);
  });
  it("uses the previous billing month before the start day and clamps short months", async () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date("2026-02-10T12:00:00Z"));
      const api = createDemoApi();
      expect(await api.providerStats("demo-anthropic")).toMatchObject({ periodStart: "2026-01-15", periodEnd: "2026-02-14" });
      await api.setProviderBillingStartDay("demo-openai", 31);
      vi.setSystemTime(new Date("2026-02-28T12:00:00Z"));
      expect(await api.providerStats("demo-openai")).toMatchObject({ periodStart: "2026-02-28", periodEnd: "2026-03-30" });
    } finally {
      vi.useRealTimers();
    }
  });
  it("starts onboarding empty without altering the populated demo", async () => {
    const onboarding = createDemoApi(true);
    expect(await onboarding.credentialStorageStatus()).toMatchObject({ state: "unknown", readVerified: false, writeVerified: false, checkedAt: null });
    expect(await onboarding.providers()).toEqual([]);
    expect(await onboarding.applications()).toEqual([]);
    expect(await onboarding.providerUsage()).toEqual([]);
    expect(await onboarding.stats()).toEqual({
      requests: 0, successRate: 0, tokensIn: 0, tokensOut: 0, averageDurationMs: 0, p95DurationMs: 0, providerTokens: [], daily: [], recent: [],
    });
    const input = { id: "", name: "Onboarding OpenAI", kind: "openai" as const, prefix: "oai", baseUrl: "https://api.openai.com/v1", defaultModel: "gpt-5-mini", isDefault: false };
    const first = await onboarding.saveProvider({ ...input, apiKey: "not-a-real-key" });
    expect(await onboarding.credentialStorageStatus()).toMatchObject({ state: "available", writeVerified: true });
    expect(first).toMatchObject({ id: "demo-provider-1", isDefault: true, hasSecret: true });
    expect(first).not.toHaveProperty("apiKey");
    expect(await onboarding.providerUsage()).toMatchObject([{ totalTokens: 0, monthTokens: 0 }]);
    expect(await onboarding.providerStats(first.id)).toMatchObject({
      providerName: "Onboarding OpenAI", current: { requests: 0, totalTokens: 0 }, historical: { requests: 0, totalTokens: 0 }, daily: [], monthly: [],
    });
    expect(await onboarding.applicationStats("missing")).toMatchObject({ applicationName: "Demo application", providers: [], daily: [], monthly: [] });
    const stats = await onboarding.providerStats(first.id);
    stats.current.totalTokens = 999;
    expect((await onboarding.providerStats(first.id)).current.totalTokens).toBe(0);
    const second = await onboarding.saveProvider({ ...input, prefix: "oai2", name: "Second provider" });
    expect(second.isDefault).toBe(false);
    expect((await onboarding.providers()).filter(provider => provider.isDefault)).toHaveLength(1);
    const app = await onboarding.saveApplication({ name: "OpenCode" });
    expect(app).toMatchObject({ port: 43100, apiKey: "ah_demo_not_a_real_key", providerId: null });
    expect(await createDemoApi(true).providers()).toEqual([]);
    expect(await createDemoApi().providers()).toHaveLength(3);
  });
  it("provides complete, isolated marketing data", async () => {
    expect(await demoApi.version()).toBe(version);
    expect(await createDemoApi(true).version()).toBe(version);
    const providers = await demoApi.providers();
    expect(providers.map(provider => provider.name)).toEqual(["OpenAI", "Anthropic", "Ollama"]);
    providers[0].name = "Changed copy";
    expect((await demoApi.providers())[0].name).toBe("OpenAI");

    const applications = await demoApi.applications();
    expect(applications).toHaveLength(3);
    applications[0].name = "Changed copy";
    expect((await demoApi.applications())[0].name).toBe("OpenCode");

    const dashboard = await demoApi.stats();
    expect(dashboard.daily).toHaveLength(30);
    expect(dashboard.recent).toHaveLength(5);
    dashboard.recent[0].application = "Changed copy";
    expect((await demoApi.stats()).recent[0].application).toBe("OpenCode");

    expect(await demoApi.providerUsage()).toHaveLength(3);
    expect(await demoApi.applicationStats("demo-opencode")).toMatchObject({ applicationName: "OpenCode", providers: [{ providerName: "OpenAI" }, { providerName: "Anthropic" }] });
    expect(await demoApi.applicationStats("demo-cursor")).toMatchObject({ applicationName: "Cursor", providers: [{ providerName: "Anthropic" }] });
    const settings = await demoApi.settings();
    expect(settings).toMatchObject({ profileId: "default", savedDataDirectory: "~/.agenthub-demo", statisticsDirectory: "~/.agenthub-demo", saved: { logConversations: false, autoCheckAvailability: true, conversationMaxFileMb: 500, requestMetadataDays: 90 } });
    const saved = await demoApi.saveSettings(settings.revision, { ...settings.saved, requestTimeoutSeconds: 2400, autoCheckAvailability: false });
    expect(saved.saved.requestTimeoutSeconds).toBe(2400);
    expect(saved.active.requestTimeoutSeconds).toBe(1800);
    expect(saved.saved.autoCheckAvailability).toBe(false);
    expect(saved.active.autoCheckAvailability).toBe(true);
    await expect(demoApi.saveSettings(settings.revision, settings.saved)).rejects.toThrow("changed outside");
    expect(await demoApi.chooseDirectory()).toBe("~/agenthub-demo-conversations");
  });

  it("supports provider interactions without external services", async () => {
    const input = { id: "", name: "Demo compatible", kind: "compatible" as const, prefix: "custom", baseUrl: "http://localhost:9000/v1", defaultModel: "demo-model", isDefault: false };
    const created = await demoApi.saveProvider({ ...input, apiKey: "fake" });
    expect(created).toMatchObject({ id: "demo-provider-4", hasSecret: true });
    expect(created).not.toHaveProperty("apiKey");
    expect(await demoApi.providerModels({ ...created })).toEqual(["gpt-5-mini", "gpt-5", "text-embedding-3-small"]);
    expect(await demoApi.checkProviderStatus(created.id)).toMatchObject({ providerId: created.id, state: "passed" });
    expect((await demoApi.providerStatuses()).some(status => status.providerId === created.id)).toBe(true);
    await expect(demoApi.checkProviderStatus("missing")).rejects.toThrow("no longer exists");

    const updated = await demoApi.saveProvider({ ...created, name: "Updated demo" });
    expect(updated.hasSecret).toBe(true);
    expect((await demoApi.providerStatuses()).some(status => status.providerId === created.id)).toBe(false);
    expect((await demoApi.providers()).find(provider => provider.id === created.id)?.name).toBe("Updated demo");

    const blank: Omit<Provider, "hasSecret"> = { ...input, prefix: "blank", id: "blank-provider", name: "Blank" };
    expect((await demoApi.saveProvider(blank)).hasSecret).toBe(false);
    expect(await demoApi.providerModels({ ...blank, kind: "anthropic" })).toEqual(["claude-sonnet-4-5", "claude-haiku-4-5"]);
    expect(await demoApi.providerModels({ ...blank, kind: "ollama" })).toEqual(["qwen3:8b", "gemma3:12b"]);

    await demoApi.setDefaultProvider(created.id);
    expect((await demoApi.providers()).find(provider => provider.id === created.id)?.isDefault).toBe(true);
    await demoApi.deleteProvider("blank-provider");
    expect((await demoApi.providers()).some(provider => provider.id === "blank-provider")).toBe(false);
  });

  it("supports application interactions in memory", async () => {
    const created = await demoApi.saveApplication({ name: "Marketing app" });
    expect(created).toMatchObject({ id: "demo-app-4", port: 43103, enabled: true, providerId: null, modelAccess: "defaultOnly", allowedModels: [] });

    const updated = await demoApi.saveApplication({ ...created, name: "Edited app", enabled: false, providerId: "demo-openai", modelAccess: "selected", allowedModels: ["gpt-5-mini"] });
    expect(updated).toMatchObject({ name: "Edited app", enabled: false, providerId: "demo-openai", modelAccess: "selected" });

    const regenerated = await demoApi.regenerateKey(created.id);
    expect(regenerated.apiKey).toBe("ah_demo_regenerated_not_a_real_key");
    await demoApi.deleteApplication(created.id);
    expect((await demoApi.applications()).some(application => application.id === created.id)).toBe(false);
  });
  it("validates prefixes and promotes a default after deletion", async () => {
    const demo = createDemoApi();
    const providers = await demo.providers();
    await expect(demo.saveProvider({ ...providers[1], prefix: "OAI" })).rejects.toThrow("already used");
    await demo.deleteProvider(providers[0].id);
    expect((await demo.providers())[0].isDefault).toBe(true);
    await demo.deleteProvider(providers[1].id);
    await demo.deleteProvider(providers[2].id);
    expect(await demo.providers()).toEqual([]);
  });

  it("updates provider billing periods", async () => {
    const initial = await demoApi.providerStats("demo-openai");
    expect(initial.daily).toHaveLength(30);
    expect(initial.monthly).toHaveLength(12);
    await demoApi.setProviderBillingStartDay("demo-openai", 15);
    expect((await demoApi.providerStats("demo-openai")).billingStartDay).toBe(15);
    await demoApi.setProviderBillingStartDay("demo-openai", 31);
    expect((await demoApi.providerStats("demo-openai")).billingStartDay).toBe(31);
    expect((await demoApi.providerStats("unknown")).providerName).toBe("Demo provider");
  });
});
