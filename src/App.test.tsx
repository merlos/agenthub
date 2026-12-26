import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";

const { invoke, openUrl } = vi.hoisted(() => ({ invoke: vi.fn(), openUrl: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl }));

const provider = { id: "p1", name: "OpenAI", kind: "openai", prefix: "oai", baseUrl: "https://api.openai.com/v1", defaultModel: "gpt", isDefault: true, hasSecret: true };
const application = { id: "a1", name: "OpenCode", port: 43100, apiKey: "ah_1234567890", providerId: "p1", enabled: true };
const stat = { id: 1, application: "OpenCode", provider: "OpenAI", model: "gpt", endpoint: "/chat/completions", modality: "text", status: 200, tokensIn: 2, tokensOut: 3, accumulatedTokensIn: 12, accumulatedTokensOut: 23, durationMs: 40, requestBytes: 10, responseBytes: 20, errorType: null, createdAt: "2026-01-01T00:00:00Z" };
const values = { portStart: 43100, portEnd: 43999, requestTimeoutSeconds: 1800, logConversations: false, autoCheckAvailability: true, conversationLogDirectory: null, conversationRetentionDays: 30, conversationMaxFileMb: 500, requestMetadataDays: 0 };
const settings = (overrides = {}) => ({ configPath: "/home/a/config.toml", profileId: "default", savedDataDirectory: "/home/a", defaultConversationLogPath: "/home/a/conversations", statisticsDirectory: "/home/a", revision: "1", saved: { ...values, ...overrides }, active: { ...values, ...overrides } });

function responses(command: string) {
  if (command === "app_version") return Promise.resolve("1.2.3-test");
  if (command === "save_provider") return Promise.resolve(provider);
  if (command === "list_providers") return Promise.resolve([provider]);
  if (command === "list_provider_statuses") return Promise.resolve([]);
  if (command === "list_provider_usage") return Promise.resolve([{ providerId: "p1", totalTokens: 5, monthTokens: 3, periodStart: "2026-01-01", periodEnd: "2026-01-31" }]);
  if (command === "list_applications") return Promise.resolve([application]);
  if (command === "dashboard_stats") return Promise.resolve({ requests: 1, successRate: 100, tokensIn: 2, tokensOut: 3, averageDurationMs: 40, p95DurationMs: 55, providerTokens: [{ provider: "OpenAI", tokensIn: 2, tokensOut: 3, averageTokensPerSecond: 75 }], daily: [{ day: "2025-12-31", requests: 0 }, { day: "2026-01-01", requests: 2 }], recent: [stat] });
  if (command === "get_settings") return Promise.resolve(settings());
  return Promise.resolve(undefined);
}
function page(path: string) { return render(<MemoryRouter initialEntries={[path]}><App/></MemoryRouter>); }

describe("App", () => {
  beforeEach(() => { invoke.mockReset().mockImplementation(responses); openUrl.mockReset().mockResolvedValue(undefined); });
  it("preserves the first provider form through a failed key save and vault setup", async () => {
    Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: function(this: HTMLDialogElement) { this.open = true; } });
    let storage = { backend: "osKeyring", state: "unknown", readVerified: false, writeVerified: false, checkedAt: null, detail: null, vaultExists: false };
    let saved = false;
    invoke.mockImplementation((command, args) => {
      if (command === "credential_storage_status") return Promise.resolve(storage);
      if (command === "list_providers") return Promise.resolve(saved ? [provider] : []);
      if (command === "list_applications") return Promise.resolve([]);
      if (command === "save_provider") {
        if (storage.backend === "osKeyring") { storage = { ...storage, state: "accessDenied" }; return Promise.reject(new Error("Could not access credential storage")); }
        saved = true; return Promise.resolve({ ...provider, ...args.provider });
      }
      if (command === "create_local_vault") { storage = { ...storage, backend: "localVault", state: "available", vaultExists: true }; return Promise.resolve(storage); }
      return responses(command);
    });
    const user = userEvent.setup(); page("/providers");
    await user.click(screen.getByText("Add provider"));
    await user.clear(screen.getByLabelText("Display name")); await user.type(screen.getByLabelText("Display name"), "My provider");
    await user.type(screen.getByLabelText("API key"), "entered-token");
    await user.click(screen.getByText("Save provider"));
    await screen.findByText(/Your provider details and entered key stay/);
    await user.click(screen.getByText("Use a password-protected vault"));
    await user.type(screen.getByLabelText("Vault password"), "vault-password");
    await user.type(screen.getByLabelText("Confirm password"), "vault-password");
    await user.click(screen.getByText("Create and use vault"));
    await screen.findByText(/Vault unlocked. Add or save/);
    expect(saved).toBe(false);
    await user.click(screen.getByText("Return to provider"));
    expect(screen.getByLabelText("Display name")).toHaveValue("My provider");
    expect(screen.getByLabelText("API key")).toHaveValue("entered-token");
    expect(screen.getByText("Save provider")).toHaveFocus();
    expect(await screen.findByText(/Keys are saved in your password-protected local vault/)).toBeInTheDocument();
    await user.click(screen.getByText("Save provider"));
    expect(await screen.findByText("Connect an application")).toHaveAttribute("href", "/applications");
    expect(invoke).toHaveBeenCalledWith("save_provider", expect.objectContaining({ provider: expect.objectContaining({ name: "My provider", apiKey: "entered-token" }) }));
  });
  it("opens credential storage and refreshes it after provider operations", async () => {
    Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: function(this: HTMLDialogElement) { this.open = true; } });
    const status = { backend: "osKeyring", state: "accessDenied", readVerified: false, writeVerified: false, checkedAt: null, detail: "Keyring unavailable", vaultExists: false };
    invoke.mockImplementation(command => command === "credential_storage_status" ? Promise.resolve(status) : command === "list_providers" ? Promise.resolve([{ ...provider, hasSecret: false, credentialState: "inaccessible" }]) : responses(command));
    const user = userEvent.setup(); page("/providers");
    expect(await screen.findByText("Storage unavailable")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Edit" }));
    expect(screen.getByLabelText("API key")).not.toBeRequired();
    expect(screen.getByLabelText("API key")).toHaveAttribute("placeholder", expect.stringContaining("Storage unavailable"));
    await user.click(screen.getByText("Change storage"));
    expect(await screen.findByText("Keyring unavailable")).toBeInTheDocument();
    await user.click(screen.getByLabelText("Close credential storage"));
    await user.click(screen.getByRole("button", { name: /Credential storage: OS keyring/ }));
    await user.click(screen.getByLabelText("Close credential storage"));
    await act(async () => { window.dispatchEvent(new Event("credential-storage-updated")); });
    expect(invoke.mock.calls.filter(call => call[0] === "list_providers").length).toBeGreaterThan(1);
  });
  it("handles credential status failures and background refresh", async () => {
    vi.useFakeTimers();
    try {
      invoke.mockImplementation(command => command === "credential_storage_status" ? Promise.reject(new Error("unavailable")) : responses(command));
      const view = page("/"); await act(async () => {});
      await act(async () => { await vi.advanceTimersByTimeAsync(60_000); });
      expect(invoke.mock.calls.filter(call => call[0] === "credential_storage_status").length).toBeGreaterThan(1);
      view.unmount();
    } finally { vi.useRealTimers(); }
  });
  it("supports opening storage without a provider request", async () => {
    const user = userEvent.setup(); page("/");
    await act(async () => { window.dispatchEvent(new Event("open-credential-storage")); });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(screen.queryByText("Return to provider")).not.toBeInTheDocument();
    await user.click(screen.getByLabelText("Close credential storage"));
  });
  it("refreshes an existing provider after keyring verification", async () => {
    let unlocked = false;
    const status = () => ({ backend: "osKeyring", state: unlocked ? "available" : "accessDenied", readVerified: unlocked, writeVerified: unlocked, checkedAt: null, detail: null, vaultExists: false });
    invoke.mockImplementation(command => command === "credential_storage_status" ? Promise.resolve(status())
      : command === "list_providers" ? Promise.resolve([{ ...provider, hasSecret: unlocked, credentialState: unlocked ? "available" : "inaccessible" }])
      : command === "verify_os_keyring" ? (unlocked = true, Promise.resolve(status()))
      : responses(command));
    const user = userEvent.setup(); page("/providers");
    await user.click(await screen.findByRole("button", { name: "Edit" }));
    await user.click(await screen.findByText("Retry access"));
    await user.click(within(screen.getByRole("dialog", { name: "Credential storage" })).getByRole("button", { name: "Retry access" }));
    await screen.findByText(/OS keyring access verified/);
    await user.click(screen.getByText("Return to provider"));
    await waitFor(() => expect(screen.getByLabelText("API key")).toHaveAttribute("placeholder", "Leave blank to keep existing key"));
    expect(screen.queryByText("Retry access")).not.toBeInTheDocument();
  });
  it("offers retry, platform help and an existing vault without closing the provider form", async () => {
    const status = { backend: "osKeyring", state: "accessDenied", readVerified: false, writeVerified: false, checkedAt: null, detail: null, vaultExists: true };
    invoke.mockImplementation(command => command === "credential_storage_status" ? Promise.resolve(status) : responses(command));
    const user = userEvent.setup(); page("/providers");
    await user.click(screen.getByText("Add provider"));
    await user.click(await screen.findByText("Retry access"));
    await user.click(screen.getByText("Return to provider"));
    await user.click(screen.getByText("Unlock help"));
    await waitFor(() => expect(openUrl).toHaveBeenCalledWith(expect.stringContaining("#")));
    await user.click(screen.getByText("Return to provider"));
    await user.click(screen.getByText("Use a password-protected vault"));
    expect(screen.getByText("Unlock local vault")).toBeInTheDocument();
    await user.click(screen.getByText("Return to provider"));
    await user.selectOptions(screen.getByLabelText("Provider type"), "ollama");
    expect(screen.queryByText("Retry access")).not.toBeInTheDocument();
    await user.type(screen.getByLabelText("API key"), "optional-token");
    expect(screen.getByText("Retry access")).toBeInTheDocument();
  });
  it("ignores a late storage response after closing the provider form", async () => {
    const status = { backend: "osKeyring", state: "unknown", readVerified: false, writeVerified: false, checkedAt: null, detail: null, vaultExists: false };
    let finish!: (value: typeof status) => void;
    let calls = 0;
    invoke.mockImplementation(command => command === "credential_storage_status"
      ? ++calls === 1 ? Promise.resolve(status) : new Promise(resolve => { finish = resolve; })
      : responses(command));
    const user = userEvent.setup(); page("/providers");
    await user.click(screen.getByText("Add provider"));
    await user.click(screen.getByText("Cancel"));
    await act(async () => { finish(status); });
    expect(screen.queryByLabelText("API key")).not.toBeInTheDocument();
  });
  it("keeps editing when refreshed provider metadata is missing or arrives after closing", async () => {
    const status = { backend: "osKeyring", state: "available", readVerified: true, writeVerified: true, checkedAt: null, detail: null, vaultExists: false };
    let calls = 0;
    let finish!: (value: typeof provider[]) => void;
    invoke.mockImplementation(command => command === "credential_storage_status" ? Promise.resolve(status)
      : command === "list_providers" ? ++calls === 1 ? Promise.resolve([provider]) : calls === 2 ? Promise.resolve([]) : new Promise(resolve => { finish = resolve; })
      : responses(command));
    const user = userEvent.setup(); page("/providers");
    await user.click(await screen.findByRole("button", { name: "Edit" }));
    expect(screen.getByLabelText("API key")).not.toBeRequired();
    await act(async () => { window.dispatchEvent(new Event("credential-storage-updated")); });
    await user.click(screen.getByText("Cancel"));
    await act(async () => { finish([provider]); });
    expect(screen.queryByLabelText("API key")).not.toBeInTheDocument();
  });
  it("shows the application version in the sidebar", async () => {
    page("/");
    expect(await screen.findByText("Version 1.2.3-test")).toBeInTheDocument();
  });
  it("handles an unavailable application version", async () => {
    invoke.mockImplementation(command => command === "app_version" ? Promise.reject(new Error("unavailable")) : responses(command));
    page("/");
    expect(await screen.findByText("Version unavailable")).toBeInTheDocument();
  });
  it("shows dashboard metrics and request rows", async () => { page("/"); expect(await screen.findByText("100.0%")).toBeInTheDocument(); expect(screen.getByText("55ms")).toBeInTheDocument(); expect(screen.queryByText("Token usage by provider")).not.toBeInTheDocument(); expect(screen.getByText("30-day traffic")).toBeInTheDocument(); expect(screen.getByText("/chat/completions")).toBeInTheDocument(); expect(screen.getByText("2026-01-01")).toBeInTheDocument(); expect(screen.getAllByText("OpenCode").length).toBeGreaterThan(0); });
  it("shows and edits applications", async () => {
    const user=userEvent.setup(); page("/applications"); expect((await screen.findAllByText("OpenCode")).length).toBeGreaterThan(0); await user.click(screen.getByText("Edit connection")); await user.clear(screen.getByLabelText("Application name")); await user.type(screen.getByLabelText("Application name"),"Editor"); await user.click(screen.getByText("Save changes")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("save_application",expect.objectContaining({application:expect.objectContaining({name:"Editor"})})));
  });
  it("selects and saves enabled application models", async () => {
    invoke.mockImplementation(command => command === "list_provider_models" ? Promise.resolve(["gpt", "other"]) : responses(command));
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    await user.click(screen.getByText("Edit connection"));
    expect(screen.getByLabelText("Model access")).toHaveValue("defaultOnly");
    await user.selectOptions(screen.getByLabelText("Model access"), "selected");
    await user.click(screen.getByText("Load models"));
    await user.click(await screen.findByLabelText("other"));
    await user.click(screen.getByLabelText("gpt"));
    await user.click(screen.getByLabelText("gpt"));
    await user.click(screen.getByText("Save changes"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("save_application", expect.objectContaining({
      application: expect.objectContaining({modelAccess:"selected", allowedModels:["other"]}),
    })));
  });
  it("preserves saved model selections and clears them when the provider changes", async () => {
    invoke.mockImplementation(command => command === "list_applications" ? Promise.resolve([{...application, modelAccess:"selected", allowedModels:["other"]}]) : responses(command));
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    await user.click(screen.getByText("Edit connection"));
    expect(screen.getByLabelText("other")).toBeChecked();
    await user.selectOptions(screen.getByLabelText("Provider"), "");
    expect(screen.queryByLabelText("other")).not.toBeInTheDocument();
    await user.click(screen.getByLabelText("Intentionally block all models"));
    await user.click(screen.getByText("Save changes"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("save_application", expect.objectContaining({
      application: expect.objectContaining({providerId:null, modelAccess:"selected", allowedModels:[]}),
    })));
  });
  it("saves all-model access without preserving a stale allowlist", async () => {
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    await user.click(screen.getByText("Edit connection"));
    await user.selectOptions(screen.getByLabelText("Model access"), "all");
    expect(screen.getByText(/including newly added models/)).toBeInTheDocument();
    await user.click(screen.getByText("Save changes"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("save_application", expect.objectContaining({
      application: expect.objectContaining({modelAccess:"all", allowedModels:[]}),
    })));
  });
  it("loads default-provider models and handles loading and discovery errors", async () => {
    let rejectModels: (error: Error) => void = () => {};
    invoke.mockImplementation(command => command === "list_provider_models"
      ? new Promise((_, reject) => { rejectModels = reject; }) : responses(command));
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    await user.click(screen.getByText("Add application"));
    await user.selectOptions(screen.getByLabelText("Model access"), "selected");
    await user.click(screen.getByText("Load models"));
    expect(screen.getByText("Loading models…")).toBeDisabled();
    expect(screen.getByLabelText("Provider")).toBeDisabled();
    expect(invoke).toHaveBeenCalledWith("list_provider_models", {provider});
    await act(async () => { rejectModels(new Error("Model endpoint unavailable")); });
    expect(await screen.findByText(/Model endpoint unavailable/)).toBeInTheDocument();
    expect(screen.getByText("Load models")).toBeEnabled();
    await user.selectOptions(screen.getByLabelText("Provider"), "p1");
    expect(screen.queryByText(/Model endpoint unavailable/)).not.toBeInTheDocument();
  });
  it("falls back to the first provider when no provider is marked default", async () => {
    const fallback = {...provider, isDefault:false};
    invoke.mockImplementation(command => command === "list_providers" ? Promise.resolve([fallback]) : command === "list_provider_models" ? Promise.resolve([]) : responses(command));
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    await user.click(screen.getByText("Add application"));
    await user.selectOptions(screen.getByLabelText("Model access"), "selected");
    await user.click(screen.getByText("Load models"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("list_provider_models", {provider:fallback}));
  });
  it("disables model discovery when there are no providers", async () => {
    invoke.mockImplementation(command => command === "list_providers" ? Promise.resolve([]) : responses(command));
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    await user.click(screen.getByText("Add application"));
    await user.selectOptions(screen.getByLabelText("Model access"), "selected");
    expect(screen.getByText("Load models")).toBeDisabled();
  });
  it("creates and deletes an application", async () => {
    const user=userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode"); await user.click(screen.getByText("Add application")); await user.type(screen.getByLabelText("Application name"),"New App"); await user.selectOptions(screen.getByLabelText("Provider"),"p1"); await user.click(screen.getByText("Create application")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("save_application",expect.anything())); await user.click(screen.getByLabelText("Delete")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("delete_application",{id:"a1"}));
  });
  it("stops an application and regenerates its key", async () => {
    const user=userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode"); await user.click(screen.getByLabelText("Stop")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("save_application",expect.objectContaining({application:expect.objectContaining({enabled:false})}))); await user.click(screen.getByLabelText("Regenerate key")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("regenerate_application_key",{id:"a1"}));
  });
  it("creates, defaults, edits, and deletes providers", async () => {
    const user=userEvent.setup(); page("/providers"); expect((await screen.findAllByText("OpenAI")).length).toBeGreaterThan(0); expect(screen.queryByText("Token usage by provider")).not.toBeInTheDocument(); expect(screen.getByText("Total tokens")).toBeInTheDocument(); expect(screen.getByText("Month tokens")).toBeInTheDocument(); expect(screen.queryByText("Input tokens")).not.toBeInTheDocument(); expect(screen.queryByText("Output tokens")).not.toBeInTheDocument(); expect(screen.queryByText("Avg. tok/s")).not.toBeInTheDocument(); expect(screen.getByText("5")).toBeInTheDocument(); expect(screen.getByText("3")).toBeInTheDocument(); expect(screen.getByRole("link", {name:"Statistics for OpenAI"})).toHaveAttribute("href","/providers/p1/stats"); await user.click(screen.getByText("Add provider")); expect(screen.getByText("Load models")).toBeDisabled(); await user.selectOptions(screen.getByLabelText("Provider type"),"deepseek"); expect(screen.getByDisplayValue("https://api.deepseek.com/v1")).toBeInTheDocument(); expect(screen.getByDisplayValue("deepseek-flash")).toBeInTheDocument(); await user.type(screen.getByLabelText("API key"),"secret"); expect(screen.getByText("Load models")).toBeEnabled(); await user.click(screen.getByText("Save provider")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("save_provider",expect.anything()));
    const buttons=screen.getAllByLabelText("Delete"); await user.click(buttons[0]); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("delete_provider",{id:"p1"}));
  });
  it("honors the active auto-check setting while keeping manual checks available", async () => {
    let statuses: unknown[] = [];
    const failed = { providerId: "p1", state: "failed", checkedAt: new Date().toISOString(), httpStatus: null, detail: "Could not connect." };
    invoke.mockImplementation((command, args) => {
      if (command === "get_settings") return Promise.resolve(settings({ autoCheckAvailability: false }));
      if (command === "list_provider_statuses") return Promise.resolve(statuses);
      if (command === "check_provider_status") { statuses = [failed]; return Promise.resolve(failed); }
      return responses(command);
    });
    const user = userEvent.setup(); page("/providers");
    await screen.findByText("OpenAI");
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("get_settings"));
    await waitFor(() => expect(screen.getByRole("button", { name: "Check OpenAI now" })).toBeEnabled());
    expect(invoke).not.toHaveBeenCalledWith("check_provider_status", { id: "p1" });
    await user.click(screen.getByRole("button", { name: "Check OpenAI now" }));
    expect(await screen.findByText("Needs attention")).toBeInTheDocument();
    await user.click(screen.getByLabelText("Edit"));
    await user.clear(screen.getByLabelText("Display name"));
    await user.type(screen.getByLabelText("Display name"), "Renamed provider");
    await user.click(screen.getByText("Save provider"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("save_provider", expect.anything()));
    expect(invoke.mock.calls.filter(([command]) => command === "check_provider_status")).toHaveLength(1);
  });
  it("auto-checks unchecked providers once and skips providers already checked", async () => {
    const second = { ...provider, id: "p2", name: "Azure", kind: "azure", prefix: "az", defaultModel: "deployment" };
    const existing = { providerId: "p1", state: "passed", checkedAt: "2026-01-01T10:00:00Z", httpStatus: null, detail: null };
    let statuses = [existing];
    invoke.mockImplementation((command, args) => {
      if (command === "list_providers") return Promise.resolve([provider, second]);
      if (command === "list_provider_statuses") return Promise.resolve(statuses);
      if (command === "check_provider_status") {
        const status = { providerId: args.id, state: "passed", checkedAt: "2026-01-01T10:00:00Z", httpStatus: null, detail: null };
        statuses = [...statuses, status];
        return Promise.resolve(status);
      }
      return responses(command);
    });
    page("/providers");
    await waitFor(() => expect(screen.getAllByText("Available")).toHaveLength(2));
    expect(invoke.mock.calls.filter(([command]) => command === "check_provider_status").map(([, args]) => args.id)).toEqual(["p2"]);
  });
  it("limits first-visit provider checks to two concurrent requests", async () => {
    const providers = [provider, { ...provider, id: "p2", name: "Azure" }, { ...provider, id: "p3", name: "DeepSeek" }];
    const pending: { id: string; resolve: (value: unknown) => void }[] = [];
    invoke.mockImplementation((command, args) => {
      if (command === "list_providers") return Promise.resolve(providers);
      if (command === "list_provider_statuses") return Promise.resolve([]);
      if (command === "check_provider_status") return new Promise(resolve => pending.push({ id: args.id, resolve }));
      return responses(command);
    });
    page("/providers");
    await waitFor(() => expect(pending).toHaveLength(2));
    expect(pending.map(check => check.id)).toEqual(["p1", "p2"]);
    await act(async () => pending[0].resolve({}));
    await waitFor(() => expect(pending).toHaveLength(3));
    expect(pending[2].id).toBe("p3");
    await act(async () => { pending[1].resolve({}); pending[2].resolve({}); });
  });
  it("formats provider check times in human-friendly units", async () => {
    const ages = [20_000, 10 * 60_000, 2 * 60 * 60_000, 2 * 24 * 60 * 60_000, 60 * 24 * 60 * 60_000, 2 * 365 * 24 * 60 * 60_000];
    const providers = ages.map((_, index) => ({ ...provider, id: `p${index}`, name: `Provider ${index}` }));
    const statuses = ages.map((age, index) => ({ providerId: `p${index}`, state: "passed", checkedAt: new Date(Date.now() - age).toISOString(), httpStatus: null, detail: null }));
    invoke.mockImplementation(command => command === "list_providers" ? Promise.resolve(providers) : command === "list_provider_statuses" ? Promise.resolve(statuses) : responses(command));
    page("/providers");
    for (const label of ["20 seconds ago", "10 minutes ago", "2 hours ago", "2 days ago", "2 months ago", "2 years ago"]) {
      expect(await screen.findByText(label)).toBeInTheDocument();
    }
  });
  it("checks a provider and shows safe failure details, time, and retry", async () => {
    const failed = { providerId: "p1", state: "failed", checkedAt: "2026-01-01T10:00:00Z", httpStatus: 401, detail: "Authentication or permission denied." };
    let statuses: unknown[] = [];
    const checkResolvers: ((value: unknown) => void)[] = [];
    invoke.mockImplementation(command => command === "check_provider_status" ? new Promise(resolve => { checkResolvers.push(resolve); }) : command === "list_provider_statuses" ? Promise.resolve(statuses) : responses(command));
    const user = userEvent.setup(); page("/providers");
    expect(await screen.findByText("Checking…")).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith("check_provider_status", { id: "p1" });
    expect(screen.queryByRole("button", { name: "Check OpenAI now" })).not.toBeInTheDocument();
    statuses = [failed];
    await act(async () => checkResolvers[0](failed));
    expect(await screen.findByText("Needs attention")).toBeInTheDocument();
    expect(screen.getByText(/\d+ (seconds|minutes|hours|days|months|years) ago/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Check OpenAI now" })).toHaveAttribute("title", "Check OpenAI now");
    await user.click(screen.getByText("Check details"));
    expect(screen.getByText(/HTTP 401\. Authentication or permission denied/)).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Check OpenAI now" }));
    expect(screen.getByText("Checking…")).toBeInTheDocument();
    statuses = [failed];
    await act(async () => checkResolvers[1](failed));
    expect(await screen.findByText("Needs attention")).toBeInTheDocument();
  });
  it("shows passed checks and safely handles check errors", async () => {
    const passed = { providerId: "p1", state: "passed", checkedAt: "2026-01-01T10:00:00Z", httpStatus: null, detail: null };
    invoke.mockImplementation(command => command === "list_provider_statuses" ? Promise.resolve([passed]) : command === "check_provider_status" ? Promise.reject(new Error("secret")) : responses(command));
    const user = userEvent.setup(); page("/providers");
    expect(await screen.findByText("Available")).toBeInTheDocument();
    const checkedTime = screen.getByText(/\d+ (seconds|minutes|hours|days|months|years) ago/);
    expect(checkedTime.tagName).toBe("TIME");
    expect(checkedTime).toHaveAttribute("title", new Date(passed.checkedAt).toLocaleString());
    expect(screen.queryByText("Check details")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Check OpenAI now" }));
    expect(await screen.findByText(/provider check could not be completed/)).toBeInTheDocument();
    expect(screen.queryByText(/secret/)).not.toBeInTheDocument();
  });
  it("refreshes a running check and reports status refresh failures", async () => {
    vi.useFakeTimers();
    const running = { providerId: "p1", state: "checking", checkedAt: "2026-01-01T10:00:00Z", httpStatus: null, detail: null };
    const failed = { ...running, state: "failed", httpStatus: null, detail: "Could not connect." };
    let calls = 0;
    invoke.mockImplementation(command => command === "list_provider_statuses" ? (++calls === 1 ? Promise.resolve([running]) : calls === 2 ? Promise.reject(new Error("offline")) : Promise.resolve([failed])) : responses(command));
    const view = page("/providers");
    try {
      await act(async () => {});
      expect(screen.getByText("Checking…")).toBeInTheDocument();
      await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
      expect(screen.getByText("Could not load provider check status.")).toBeInTheDocument();
      await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
      fireEvent.click(screen.getByText("Check details"));
      expect(screen.getByText("Could not connect.")).toBeVisible();
    } finally { view.unmount(); vi.useRealTimers(); }
  });
  it("reports failure to reload status after a check", async () => {
    let calls = 0;
    const connected = { providerId: "p1", state: "passed", checkedAt: "2026-01-01T10:00:00Z", httpStatus: null, detail: null };
    invoke.mockImplementation(command => command === "list_provider_statuses" ? (++calls === 1 ? Promise.resolve([connected]) : Promise.reject(new Error("offline"))) : command === "check_provider_status" ? Promise.resolve({}) : responses(command));
    const user = userEvent.setup(); page("/providers");
    await screen.findByText("Available");
    await user.click(screen.getByRole("button", { name: "Check OpenAI now" }));
    expect(await screen.findByText("Could not load provider check status.")).toBeInTheDocument();
  });
  it("configures Ollama without an API key", async () => {
    const ollama={...provider,id:"ollama",name:"Ollama",kind:"ollama",baseUrl:"http://localhost:11434/v1",defaultModel:"llama3.2",hasSecret:false}; invoke.mockImplementation((command:string)=>command==="list_providers"?Promise.resolve([ollama]):command==="list_provider_models"?Promise.resolve(["gemma3","llama3.2"]):responses(command)); const user=userEvent.setup(); page("/providers"); expect(await screen.findByText("Local")).toBeInTheDocument(); await user.click(screen.getByText("Add provider")); await user.selectOptions(screen.getByLabelText("Provider type"),"ollama"); expect(screen.getByLabelText("Display name")).toHaveValue("Ollama"); expect(screen.getByDisplayValue("http://localhost:11434/v1")).toBeInTheDocument(); expect(screen.getByDisplayValue("llama3.2")).toBeInTheDocument(); expect(screen.getByLabelText("API key")).not.toBeRequired(); expect(screen.getByLabelText("API key")).toHaveAttribute("placeholder","Optional"); await user.click(screen.getByText("Load models")); await waitFor(()=>expect(document.querySelector('datalist option[value="gemma3"]')).toBeInTheDocument()); await user.click(screen.getByText("Save provider")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("save_provider",expect.objectContaining({provider:expect.objectContaining({kind:"ollama",name:"Ollama",defaultModel:"llama3.2"})})));
  });
  it("ignores pending log refresh results after unmount", async () => {
    for (const fail of [false, true]) {
      let complete!: (value: unknown) => void; let reject!: (error: Error) => void;
      invoke.mockImplementation(command => command === "dashboard_stats" ? new Promise((resolve, rej) => { complete = resolve; reject = rej; }) : responses(command));
      const view = page("/logs"); await act(async () => {}); view.unmount();
      await act(async () => { if (fail) reject(new Error("offline")); else complete({ recent: [] }); });
    }
  });
  it("shows and filters logs with friendly durations", async () => {
    const rows=[stat,{...stat,id:2,application:"Terminal",durationMs:30_000},{...stat,id:3,application:"Long task",durationMs:393_000},{...stat,id:4,application:"Minute task",durationMs:60_000}];
    invoke.mockImplementation((command:string)=>command==="dashboard_stats"?Promise.resolve({...responses,requests:4,daily:[],recent:rows}):responses(command));
    const user=userEvent.setup(); const view=page("/logs"); expect(await screen.findByText("40ms")).toBeInTheDocument(); expect(screen.getByText("Tokens (in/out)")).toBeInTheDocument(); expect(screen.getByText("Accumulated (in/out)")).toBeInTheDocument(); expect(screen.getAllByText("2 / 3").length).toBeGreaterThan(0); expect(screen.getAllByText("12 / 23").length).toBeGreaterThan(0); expect(screen.getByText("30s")).toBeInTheDocument(); expect(screen.getByText("6m 33s")).toBeInTheDocument(); expect(screen.getByText("1m")).toBeInTheDocument(); const filter=screen.getByLabelText("Filter requests"); await user.type(filter,"terminal"); expect(screen.getByText("Terminal")).toBeInTheDocument(); expect(screen.queryByText("Long task")).not.toBeInTheDocument(); await user.clear(filter); await user.type(filter,"no match"); expect(screen.getByText("No matching requests")).toBeInTheDocument(); view.unmount(); page("/settings"); expect(await screen.findByText("Log prompts and conversations")).toBeInTheDocument(); expect(screen.getByText("/home/a/config.toml")).toBeInTheDocument();
  });
  it("auto-refreshes logs, preserves filters, and pauses and resumes polling", async () => {
    vi.useFakeTimers();
    const view = page("/logs");
    try {
      await act(async () => {});
      expect(screen.getByRole("button", { name: "Disable auto-refresh" })).toHaveAttribute("aria-pressed", "true");
      fireEvent.change(screen.getByLabelText("Filter requests"), { target: { value: "terminal" } });
      expect(screen.getByText("No matching requests")).toBeInTheDocument();
      invoke.mockImplementation(command => command === "dashboard_stats" ? Promise.resolve({ recent: [{ ...stat, application: "Terminal" }] }) : responses(command));
      await act(async () => { await vi.advanceTimersByTimeAsync(5_000); });
      expect(screen.getByText("Terminal")).toBeInTheDocument();
      expect(screen.getByLabelText("Filter requests")).toHaveValue("terminal");
      fireEvent.click(screen.getByRole("button", { name: "Disable auto-refresh" }));
      const count = invoke.mock.calls.length;
      await act(async () => { await vi.advanceTimersByTimeAsync(10_000); });
      expect(invoke).toHaveBeenCalledTimes(count);
      fireEvent.click(screen.getByRole("button", { name: "Enable auto-refresh" }));
      await act(async () => {});
      expect(invoke).toHaveBeenCalledTimes(count + 1);
      view.unmount();
      await vi.advanceTimersByTimeAsync(10_000);
      expect(invoke).toHaveBeenCalledTimes(count + 1);
    } finally { view.unmount(); vi.useRealTimers(); }
  });
  it("reports refresh errors and recovers on the next poll", async () => {
    vi.useFakeTimers();
    invoke.mockRejectedValueOnce(new Error("logs offline"));
    const view = page("/logs");
    try {
      await act(async () => {});
      expect(screen.getByText(/logs offline/)).toBeInTheDocument();
      await act(async () => { await vi.advanceTimersByTimeAsync(5_000); });
      expect(screen.queryByText(/logs offline/)).not.toBeInTheDocument();
      expect(screen.getByText("OpenCode")).toBeInTheDocument();
    } finally { view.unmount(); vi.useRealTimers(); }
  });
  it.each([false, true])("ignores in-flight refresh results after leaving the page (failure: %s)", async failure => {
    vi.useFakeTimers();
    let resolve!: (value: unknown) => void;
    let reject!: (error: Error) => void;
    invoke.mockImplementation(command => command === "app_version" ? responses(command) : new Promise((ok, fail) => { resolve = ok; reject = fail; }));
    const refreshCalls = () => invoke.mock.calls.filter(([command]) => command === "dashboard_stats").length;
    const view = page("/logs");
    try {
      await act(async () => { await vi.advanceTimersByTimeAsync(10_000); });
      expect(refreshCalls()).toBe(1);
      view.unmount();
      await act(async () => { if (failure) reject(new Error("late error")); else resolve({ recent: [stat] }); });
      await vi.advanceTimersByTimeAsync(10_000);
      expect(refreshCalls()).toBe(1);
    } finally { view.unmount(); vi.useRealTimers(); }
  });
  it("closes dialogs with cancel, close, and backdrop", async () => { const user=userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode"); await user.click(screen.getByText("Add application")); await user.click(screen.getByText("Cancel")); expect(screen.queryByText("Create application")).not.toBeInTheDocument(); await user.click(screen.getByText("Add application")); await user.click(screen.getByLabelText("Close")); await user.click(screen.getByText("Add application")); fireEvent.mouseDown(document.querySelector(".modal-bg")!); expect(screen.queryByText("Create application")).not.toBeInTheDocument(); });
  it("renders stopped apps, fallback providers, and copy feedback", async () => {
    invoke.mockImplementation((command: string) => command === "list_applications" ? Promise.resolve([{ ...application, enabled: false, providerId: null }]) : command === "list_providers" ? Promise.resolve([]) : responses(command));
    const user=userEvent.setup(); page("/applications"); expect(await screen.findByText("Stopped")).toBeInTheDocument(); expect(screen.getByText("Default provider")).toBeInTheDocument(); await user.click(screen.getAllByLabelText("Copy")[0]); await new Promise(resolve => setTimeout(resolve, 1250)); vi.mocked(window.confirm).mockReturnValueOnce(false); await user.click(screen.getByLabelText("Regenerate key")); expect(invoke).not.toHaveBeenCalledWith("regenerate_application_key",expect.anything()); vi.mocked(window.confirm).mockReturnValueOnce(false); await user.click(screen.getByLabelText("Delete")); expect(invoke).not.toHaveBeenCalledWith("delete_application",expect.anything());
  });
  it("handles non-default providers and provider editing", async () => {
    const alternate={...provider,isDefault:false,hasSecret:false}; invoke.mockImplementation((command:string)=>command==="list_providers"?Promise.resolve([alternate]):responses(command));
    const user=userEvent.setup(); page("/providers"); expect(await screen.findByText("No key")).toBeInTheDocument(); await user.click(screen.getByText("Make default")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("set_default_provider",{id:"p1"})); vi.mocked(window.confirm).mockReturnValueOnce(false); await user.click(screen.getByLabelText("Delete")); expect(invoke).not.toHaveBeenCalledWith("delete_provider",expect.anything()); await user.click(screen.getByLabelText("Edit")); expect(screen.getByLabelText("API key")).toHaveAttribute("placeholder","Paste API key"); await user.type(screen.getByLabelText("API key"),"key"); await user.clear(screen.getByLabelText("Display name")); await user.type(screen.getByLabelText("Display name"),"Updated"); await user.clear(screen.getByLabelText("Base URL")); await user.type(screen.getByLabelText("Base URL"),"https://example.com/v1/"); await user.clear(screen.getByLabelText("Default model")); await user.type(screen.getByLabelText("Default model"),"new-model"); await user.click(screen.getByText("Save provider")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("save_provider",expect.objectContaining({provider:expect.objectContaining({name:"Updated",baseUrl:"https://example.com/v1"})})));
  });
  it("renders empty states, failures, enabled logging, and error statuses", async () => {
    invoke.mockImplementation((command:string)=>{if(command==="list_applications"||command==="list_providers")return Promise.resolve([]);if(command==="dashboard_stats")return Promise.resolve({requests:1,successRate:0,tokensIn:0,tokensOut:0,averageDurationMs:1,p95DurationMs:2,daily:[],recent:[{...stat,status:500,errorType:"upstream_error"}]});if(command==="get_settings")return Promise.resolve(settings({logConversations:true,conversationLogDirectory:"/tmp/logs",conversationRetentionDays:7,requestMetadataDays:14}));return responses(command)});
    let view=page("/applications"); expect(await screen.findByText("Connect your first application")).toBeInTheDocument(); view.unmount(); view=page("/providers"); expect(await screen.findByText("Add your first provider")).toBeInTheDocument(); const user=userEvent.setup(); await user.click(screen.getByText("Add provider")); await user.selectOptions(screen.getByLabelText("Provider type"),"compatible"); expect(screen.getByDisplayValue("Custom provider")).toBeInTheDocument(); await user.click(screen.getByText("Cancel")); view.unmount(); view=page("/logs"); expect(await screen.findByText("500")).toHaveClass("warn"); view.unmount(); page("/settings"); expect(await screen.findByLabelText("Log prompts and conversations")).toBeChecked(); expect(screen.getByLabelText("How many days should statistics be kept?")).toHaveValue(14);
  });
  it("renders backend loading errors", async () => {
    invoke.mockImplementation((command:string)=>command==="dashboard_stats"?Promise.reject(new Error("stats offline")):responses(command)); page("/"); expect(await screen.findByText(/stats offline/)).toBeInTheDocument();
  });
  it("handles application loading and mutation errors", async () => {
    invoke.mockImplementation((command:string)=>command==="list_applications"?Promise.reject(new Error("apps offline")):responses(command)); let view=page("/applications"); expect(await screen.findByText(/apps offline/)).toBeInTheDocument(); view.unmount();
    invoke.mockImplementation((command:string)=>command==="save_application"?Promise.reject(new Error("save failed")):responses(command)); const user=userEvent.setup(); view=page("/applications"); await screen.findAllByText("OpenCode"); await user.click(screen.getByText("Edit connection")); await user.click(screen.getByText("Save changes")); expect(await screen.findByText(/save failed/)).toBeInTheDocument(); await user.click(screen.getByLabelText("Close")); await user.click(screen.getByLabelText("Stop")); expect(await screen.findByText(/save failed/)).toBeInTheDocument();
    invoke.mockImplementation((command:string)=>command==="regenerate_application_key"?Promise.reject(new Error("key failed")):responses(command)); await user.click(screen.getByLabelText("Regenerate key")); expect(await screen.findByText(/key failed/)).toBeInTheDocument();
  });
  it("handles provider loading and saving errors", async () => {
    invoke.mockImplementation((command:string)=>command==="list_providers"?Promise.reject(new Error("providers offline")):responses(command)); let view=page("/providers"); expect(await screen.findByText(/providers offline/)).toBeInTheDocument(); view.unmount();
    invoke.mockImplementation((command:string)=>command==="save_provider"?Promise.reject(new Error("provider failed")):command==="list_provider_models"?Promise.reject(new Error("models failed")):responses(command)); const user=userEvent.setup(); page("/providers"); await screen.findAllByText("OpenAI"); await user.click(screen.getByLabelText("Edit")); expect(screen.getByLabelText("API key")).toHaveAttribute("placeholder","Leave blank to keep existing key"); await user.click(screen.getByText("Load models")); expect(await screen.findByText(/models failed/)).toBeInTheDocument(); await user.click(screen.getByText("Save provider")); expect(await screen.findByText(/provider failed/)).toBeInTheDocument();
  });
  it("uses default provider, cancellation, fallbacks, and unlimited retention", async () => {
    const missingFields={...stat,endpoint:"",modality:"",errorType:null}; invoke.mockImplementation((command:string)=>{if(command==="dashboard_stats")return Promise.resolve({requests:1,successRate:100,tokensIn:0,tokensOut:0,averageDurationMs:0,p95DurationMs:0,daily:[],recent:[missingFields]});if(command==="get_settings")return Promise.resolve(settings({logConversations:true,conversationLogDirectory:"/logs",conversationRetentionDays:0,requestMetadataDays:0}));return responses(command)});
    let view=page("/"); expect(await screen.findByText("unknown")).toBeInTheDocument(); expect(screen.getByText("—")).toBeInTheDocument(); view.unmount(); const user=userEvent.setup(); view=page("/applications"); await screen.findAllByText("OpenCode"); await user.click(screen.getByText("Add application")); await user.type(screen.getByLabelText("Application name"),"Default App"); await user.click(screen.getByText("Create application")); await waitFor(()=>expect(invoke).toHaveBeenCalledWith("save_application",expect.objectContaining({application:expect.objectContaining({providerId:null})}))); view.unmount(); page("/settings"); expect(await screen.findByLabelText("How many days should conversation logs be kept?")).toHaveValue(0); expect(screen.getByLabelText("How many days should statistics be kept?")).toHaveValue(0);
  });
  it("previews client configurations after save and from application cards", async () => {
    const p2 = { ...provider, id: "p2", name: "Anthropic", prefix: "ant", isDefault: false };
    const app = { ...application, modelAccess: "selected", allowedModels: ["gpt"], providers: [{ providerId: "p1", modelAccess: "selected", allowedModels: ["gpt"] }, { providerId: "p2", modelAccess: "defaultOnly", allowedModels: [] }] };
    invoke.mockImplementation(command => command === "list_providers" ? Promise.resolve([provider, p2]) : command === "list_applications" ? Promise.resolve([app]) : command === "save_application" ? Promise.resolve(app) : command === "list_provider_models" ? Promise.resolve(["gpt"]) : responses(command));
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    expect(screen.getByText("OpenAI [oai], Anthropic [ant]")).toBeInTheDocument();
    await user.click(screen.getByText("Configure client"));
    await user.selectOptions(screen.getByLabelText("Client model"), "ant/gpt");
    await user.click(screen.getAllByLabelText("Copy").at(-1)!);
    const config = JSON.parse(await navigator.clipboard.readText());
    expect(config).toEqual({ baseURL: "http://localhost:43100/v1", apiKey: application.apiKey, model: "ant/gpt" });
    await user.click(screen.getByText("Done"));
    await user.click(screen.getByText("Edit connection"));
    await user.click(screen.getByText("Save changes"));
    expect(await screen.findByRole("heading", { name: "Configure OpenCode" })).toBeInTheDocument();
    await user.click(screen.getByLabelText("Close"));
  });
  it("shows unavailable providers and empty configuration models", async () => {
    invoke.mockImplementation(command => command === "list_applications" ? Promise.resolve([{ ...application, providerId: "missing", modelAccess: "selected", allowedModels: [] }]) : responses(command));
    const user = userEvent.setup(); page("/applications"); await screen.findAllByText("OpenCode");
    expect(screen.getByText("Unavailable provider")).toBeInTheDocument();
    expect(screen.getByText("No models enabled")).toBeInTheDocument();
    await user.click(screen.getByText("Configure client"));
    expect(screen.getByLabelText("Client model")).toHaveValue("");
    await user.click(screen.getByText("Done"));
  });
  it("validates duplicate prefixes, warns on edits, and refreshes health", async () => {
    const p2 = { ...provider, id: "p2", name: "Other", prefix: "other", isDefault: false };
    invoke.mockImplementation(command => command === "list_providers" ? Promise.resolve([provider, p2]) : command === "list_provider_models" ? Promise.resolve(["gpt"]) : responses(command));
    const user = userEvent.setup(); page("/providers"); await screen.findAllByText("OpenAI");
    await user.click(screen.getAllByLabelText("Edit")[0]);
    await user.click(screen.getByText("Load models"));
    await user.click(await screen.findByText("Refresh models"));
    expect(invoke).toHaveBeenCalledWith("list_provider_models", { provider: expect.objectContaining({ id: "p1" }), refresh: true });
    const prefix = screen.getByLabelText("Model prefix");
    await user.clear(prefix); await user.type(prefix, "other");
    await user.click(screen.getByText("Save provider"));
    expect(screen.getByText(/already used/)).toBeInTheDocument();
    await user.clear(prefix); await user.type(prefix, "new");
    expect(screen.getByText(/Changing this prefix/)).toBeInTheDocument();
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await user.click(screen.getByText("Save provider"));
    expect(invoke).not.toHaveBeenCalledWith("save_provider", expect.anything());
    await user.click(screen.getByText("Save provider"));
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining("OpenCode"));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("save_provider", { provider: expect.objectContaining({ prefix: "new" }) }));
  });
  it("reports provider deletion and affected-application lookup errors", async () => {
    invoke.mockImplementation(command => command === "list_applications" ? Promise.reject(new Error("lookup failed")) : command === "delete_provider" ? Promise.reject(new Error("delete failed")) : responses(command));
    const user = userEvent.setup(); page("/providers");
    expect(await screen.findByText(/lookup failed/)).toBeInTheDocument();
    await user.click(screen.getByLabelText("Delete"));
    expect(await screen.findByText(/delete failed/)).toBeInTheDocument();
  });
  it("warns when deleting the global default and renders public log IDs", async () => {
    invoke.mockImplementation(command => command === "list_applications" ? Promise.resolve([{ ...application, providerId: null }]) : command === "dashboard_stats" ? Promise.resolve({ requests: 1, recent: [{ ...stat, publicModel: "oai/gpt" }] }) : responses(command));
    const user = userEvent.setup(); const view = page("/providers"); await screen.findAllByText("OpenAI");
    await user.click(screen.getByLabelText("Delete"));
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining("Affected applications: OpenCode"));
    view.unmount(); page("/logs");
    expect(await screen.findByText("oai/gpt")).toHaveAttribute("title", "Upstream model: gpt");
    await user.type(screen.getByLabelText("Filter requests"), "oai/");
    expect(screen.getByText("oai/gpt")).toBeInTheDocument();
  });
  it("confirms prefix changes even without affected applications", async () => {
    invoke.mockImplementation(command => command === "list_applications" ? Promise.resolve([]) : responses(command));
    const user = userEvent.setup(); page("/providers"); await screen.findAllByText("OpenAI");
    await user.click(screen.getByLabelText("Edit"));
    await user.clear(screen.getByLabelText("Model prefix"));
    await user.type(screen.getByLabelText("Model prefix"), "new");
    await user.click(screen.getByText("Save provider"));
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining("Continue?"));
  });
});
