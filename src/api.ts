import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { Application, ApplicationStats, DashboardStats, Provider, ProviderStats, ProviderStatus, ProviderUsage, Settings, SettingsValues } from "./types";
import { createDemoApi, demoApi } from "./demoApi";

export interface AgenthubApi {
  version(): Promise<string>;
  providers(): Promise<Provider[]>;
  saveProvider(provider: Omit<Provider, "hasSecret"> & { apiKey?: string }): Promise<Provider>;
  providerModels(provider: Omit<Provider, "hasSecret"> & { apiKey?: string }, refresh?: boolean): Promise<string[]>;
  providerStatuses(): Promise<ProviderStatus[]>;
  checkProviderStatus(id: string): Promise<ProviderStatus>;
  deleteProvider(id: string): Promise<void>;
  setDefaultProvider(id: string): Promise<void>;
  applications(): Promise<Application[]>;
  saveApplication(application: Partial<Application> & Pick<Application, "name">): Promise<Application>;
  deleteApplication(id: string): Promise<void>;
  regenerateKey(id: string): Promise<Application>;
  applicationStats(id: string): Promise<ApplicationStats>;
  stats(): Promise<DashboardStats>;
  providerUsage(): Promise<ProviderUsage[]>;
  providerStats(id: string): Promise<ProviderStats>;
  setProviderBillingStartDay(id: string, day: number): Promise<void>;
  settings(): Promise<Settings>;
  saveSettings(revision: string, settings: SettingsValues): Promise<Settings>;
  chooseDirectory(): Promise<string | null>;
}

export const tauriApi: AgenthubApi = {
  version: () => invoke<string>("app_version"),
  providers: () => invoke<Provider[]>("list_providers"),
  saveProvider: (provider: Omit<Provider, "hasSecret"> & { apiKey?: string }) => invoke<Provider>("save_provider", { provider }),
  providerModels: (provider: Omit<Provider, "hasSecret"> & { apiKey?: string }, refresh?: boolean) => invoke<string[]>("list_provider_models", refresh === undefined ? { provider } : { provider, refresh }),
  providerStatuses: () => invoke<ProviderStatus[]>("list_provider_statuses"),
  checkProviderStatus: (id: string) => invoke<ProviderStatus>("check_provider_status", { id }),
  deleteProvider: (id: string) => invoke<void>("delete_provider", { id }),
  setDefaultProvider: (id: string) => invoke<void>("set_default_provider", { id }),
  applications: () => invoke<Application[]>("list_applications"),
  saveApplication: (application: Partial<Application> & Pick<Application, "name">) => invoke<Application>("save_application", { application }),
  deleteApplication: (id: string) => invoke<void>("delete_application", { id }),
  regenerateKey: (id: string) => invoke<Application>("regenerate_application_key", { id }),
  applicationStats: (id: string) => invoke<ApplicationStats>("application_stats", { id }),
  stats: () => invoke<DashboardStats>("dashboard_stats"),
  providerUsage: () => invoke<ProviderUsage[]>("list_provider_usage"),
  providerStats: (id: string) => invoke<ProviderStats>("provider_stats", { id }),
  setProviderBillingStartDay: (id: string, day: number) => invoke<void>("set_provider_billing_start_day", { id, day }),
  settings: () => invoke<Settings>("get_settings"),
  saveSettings: (revision, settings) => invoke<Settings>("save_settings", { revision, settings }),
  chooseDirectory: () => open({ directory: true, multiple: false, title: "Select conversation log folder" }),
};

export const selectApi = (demo: boolean, search = ""): AgenthubApi => {
  if (!demo) return tauriApi;
  return new URLSearchParams(search).get("demoScenario") === "onboarding" ? createDemoApi(true) : demoApi;
};
export const api: AgenthubApi = selectApi(import.meta.env.VITE_DEMO_MODE === "true", window.location.search);
