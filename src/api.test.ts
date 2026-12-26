import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn().mockResolvedValue("/chosen") }));

describe("api", () => {
  beforeEach(() => invoke.mockReset().mockResolvedValue(undefined));
  it("maps every operation to its Tauri command", async () => {
    const { api, selectApi, tauriApi } = await import("./api");
    const provider = { id: "p", name: "P", kind: "openai" as const, prefix: "p", baseUrl: "u", defaultModel: "m", isDefault: true };
    const app = { id: "a", name: "A", port: 1, apiKey: "k", providerId: null, enabled: true };
    await api.version(); await api.providers(); await api.saveProvider(provider); await api.providerModels(provider); await api.providerStatuses(); await api.checkProviderStatus("p"); await api.deleteProvider("p"); await api.setDefaultProvider("p");
    await api.applications(); await api.saveApplication(app); await api.deleteApplication("a"); await api.regenerateKey("a"); await api.applicationStats("a");
    await api.stats(); await api.settings(); await api.providerUsage(); await api.providerStats("p"); await api.setProviderBillingStartDay("p", 15);
    expect(invoke.mock.calls.map(c => c[0])).toEqual(["app_version","list_providers","save_provider","list_provider_models","list_provider_statuses","check_provider_status","delete_provider","set_default_provider","list_applications","save_application","delete_application","regenerate_application_key","application_stats","dashboard_stats","get_settings","list_provider_usage","provider_stats","set_provider_billing_start_day"]);
    expect(invoke).toHaveBeenCalledWith("check_provider_status", { id: "p" });
    expect(invoke).toHaveBeenCalledWith("application_stats", { id: "a" });
    expect(invoke).toHaveBeenCalledWith("provider_stats", { id: "p" });
    expect(invoke).toHaveBeenCalledWith("set_provider_billing_start_day", { id: "p", day: 15 });
    expect(invoke).toHaveBeenCalledWith("delete_application", { id: "a" });
    expect(selectApi(false)).toBe(tauriApi);
    expect(selectApi(true)).not.toBe(tauriApi);
    expect(selectApi(false, "?demoScenario=onboarding")).toBe(tauriApi);
    expect(selectApi(true, "?demoScenario=unknown")).toBe(selectApi(true));
    expect(await selectApi(true, "?demoScenario=onboarding").providers()).toEqual([]);
    await api.providerModels(provider, true);
    expect(invoke).toHaveBeenCalledWith("list_provider_models", { provider, refresh: true });
    const settings = { portStart: 1, portEnd: 2, requestTimeoutSeconds: 30, logConversations: false, autoCheckAvailability: true, conversationLogDirectory: null, conversationRetentionDays: 30, conversationMaxFileMb: 10, requestMetadataDays: 0 };
    await api.saveSettings("rev", settings);
    expect(invoke).toHaveBeenCalledWith("save_settings", { revision: "rev", settings });
    expect(await api.chooseDirectory()).toBe("/chosen");
    await api.credentialStorageStatus(); await api.verifyOsKeyring(); await api.createLocalVault("password", false); await api.unlockLocalVault("password"); await api.lockLocalVault(); await api.selectOsKeyring();
    expect(invoke).toHaveBeenCalledWith("credential_storage_status");
    expect(invoke).toHaveBeenCalledWith("verify_os_keyring");
    expect(invoke).toHaveBeenCalledWith("create_local_vault", { password: "password", reset: false });
    expect(invoke).toHaveBeenCalledWith("unlock_local_vault", { password: "password" });
    expect(invoke).toHaveBeenCalledWith("lock_local_vault");
    expect(invoke).toHaveBeenCalledWith("select_os_keyring");
  });
});
