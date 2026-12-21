import type { Application, ApplicationProvider, Provider, ProviderKind } from "./types";

export function suggestedPrefix(kind: ProviderKind, name: string, providers: Provider[], id = ""): string {
  const defaults: Partial<Record<ProviderKind, string>> = { openai: "oai", anthropic: "ant", google: "gem", azure: "az", aws: "aws", openrouter: "or", deepseek: "ds", ollama: "ollama" };
  const base = (defaults[kind] ?? (name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "custom")).slice(0, 64);
  const used = new Set(providers.filter(provider => provider.id !== id).map(provider => provider.prefix.toLowerCase()));
  let prefix = base, suffix = 2;
  while (used.has(prefix)) { const number = String(suffix++); prefix = `${base.slice(0, 64 - number.length)}${number}`; }
  return prefix;
}

export function connectionProviders(app: Partial<Application>): ApplicationProvider[] {
  if (app.providers?.length) return app.providers;
  return app.providerId ? [{ providerId: app.providerId, modelAccess: app.modelAccess ?? "defaultOnly", allowedModels: app.allowedModels ?? [] }] : [];
}

export function connectionModelIds(app: Partial<Application>, providers: Provider[]): string[] {
  const bindings = connectionProviders(app);
  const selected = bindings.length ? bindings : [{ providerId: providers.find(provider => provider.isDefault)?.id ?? providers[0]?.id ?? "", modelAccess: app.modelAccess ?? "defaultOnly", allowedModels: app.allowedModels ?? [] }];
  return selected.flatMap(binding => {
    const provider = providers.find(provider => provider.id === binding.providerId);
    if (!provider) return [];
    const models = binding.modelAccess === "selected" ? binding.allowedModels : [provider.defaultModel];
    return models.map(model => bindings.length > 1 ? `${provider.prefix}/${model}` : model);
  });
}
