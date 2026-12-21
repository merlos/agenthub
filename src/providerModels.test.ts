import { describe, expect, it } from "vitest";
import { connectionModelIds, connectionProviders, suggestedPrefix } from "./providerModels";
import type { Provider, ProviderKind } from "./types";

const provider: Provider = { id: "p", name: "Azure", prefix: "az", kind: "azure", defaultModel: "shared", baseUrl: "https://example.com", isDefault: true, hasSecret: true };

describe("provider model names", () => {
  it("suggests safe unique prefixes for every provider type", () => {
    const defaults: Record<ProviderKind, string> = { openai: "oai", anthropic: "ant", google: "gem", azure: "az", aws: "aws", openrouter: "or", deepseek: "ds", ollama: "ollama", compatible: "custom-name" };
    for (const [kind, prefix] of Object.entries(defaults)) expect(suggestedPrefix(kind as ProviderKind, "Custom Name", [])).toBe(prefix);
    expect(suggestedPrefix("azure", "Azure", [provider, { ...provider, id: "p2", prefix: "AZ2" }])).toBe("az3");
    expect(suggestedPrefix("azure", "Azure", [provider], "p")).toBe("az");
    expect(suggestedPrefix("compatible", "***", [])).toBe("custom");
    expect(suggestedPrefix("compatible", " My local endpoint! ", [])).toBe("my-local-endpoint");
    expect(suggestedPrefix("compatible", "a".repeat(100), [])).toBe("a".repeat(64));
    expect(suggestedPrefix("compatible", "a".repeat(100), [{ ...provider, prefix: "a".repeat(64) }])).toBe(`${"a".repeat(63)}2`);
  });
  it("reads explicit and legacy connections", () => {
    expect(connectionProviders({})).toEqual([]);
    expect(connectionProviders({ providerId: null, providers: [] })).toEqual([]);
    expect(connectionProviders({ providerId: "p" })).toEqual([{ providerId: "p", modelAccess: "defaultOnly", allowedModels: [] }]);
    const bindings = [{ providerId: "p", modelAccess: "selected" as const, allowedModels: ["one"] }];
    expect(connectionProviders({ providers: bindings })).toBe(bindings);
    expect(connectionProviders({ providerId: "p", modelAccess: "all", allowedModels: ["one"] })).toEqual([{ ...bindings[0], modelAccess: "all" }]);
  });
  it("previews qualified IDs without confusing upstream slashes", () => {
    expect(connectionModelIds({}, [])).toEqual([]);
    expect(connectionModelIds({}, [provider])).toEqual(["shared"]);
    expect(connectionModelIds({ modelAccess: "selected", allowedModels: [] }, [provider])).toEqual([]);
    expect(connectionModelIds({ modelAccess: "selected", allowedModels: ["one"] }, [{ ...provider, isDefault: false }])).toEqual(["one"]);
    expect(connectionModelIds({ providerId: "missing" }, [provider])).toEqual([]);
    expect(connectionModelIds({ providers: [{ providerId: "p", modelAccess: "selected", allowedModels: ["shared", "vendor/model"] }, { providerId: "p2", modelAccess: "all", allowedModels: [] }] }, [provider, { ...provider, id: "p2", prefix: "other" }])).toEqual(["az/shared", "az/vendor/model", "other/shared"]);
  });
});
