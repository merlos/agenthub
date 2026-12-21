import { useEffect, useState } from "react";
import { api } from "./api";
import { connectionProviders } from "./providerModels";
import type { Application, ApplicationProvider, ModelAccess, Provider } from "./types";

export type ConnectionInput = Pick<Application, "name" | "providerId" | "modelAccess" | "allowedModels" | "providers">;

export function ModelPolicy({ provider, policy, onChange, blockAll, onBlock, multiple = false, automatic = false, onLoading }: {
  provider?: Provider; policy: ApplicationProvider; onChange: (policy: ApplicationProvider) => void;
  blockAll: boolean; onBlock: (block: boolean) => void;
  multiple?: boolean; automatic?: boolean; onLoading?: (loading: boolean) => void;
}) {
  const [models, setModels] = useState<string[]>([]), [loading, setLoading] = useState(false), [error, setError] = useState("");
  const [checked, setChecked] = useState(false), [search, setSearch] = useState("");
  const load = async (refresh = false) => {
    if (!provider) return;
    setLoading(true); onLoading?.(true); setError(""); setChecked(false);
    try { setModels(await api.providerModels(provider, refresh ? true : undefined)); setChecked(true); }
    catch (error) { setError(String(error)); }
    finally { setLoading(false); onLoading?.(false); }
  };
  useEffect(() => { if (automatic) void load(); }, []); // Each provider card owns its independent request.
  const choices = [...new Set([...models, ...policy.allowedModels])].sort().filter(model => model.toLowerCase().includes(search.toLowerCase()));
  const label = multiple ? `Model access for ${provider?.name}` : "Model access";
  return <section className="model-policy">
    {multiple && <h3>{provider?.name} <code>{provider?.prefix}/</code></h3>}
    <p className="help" role="status">{!provider ? "No provider configured" : loading ? "Checking provider…" : error ? "Provider check failed" : checked ? "Model catalog available · cached for up to 5 minutes" : provider.hasSecret || provider.kind === "ollama" || provider.kind === "compatible" ? "Credentials configured · connection not checked" : "Missing API key"}</p>
    <label>{label}<select value={policy.modelAccess} onChange={event => onChange({ ...policy, modelAccess: event.target.value as ModelAccess })}>
      <option value="defaultOnly">Default model only</option><option value="selected">Selected models</option><option value="all">All provider models</option>
    </select></label>
    {policy.modelAccess === "defaultOnly" && <p className="help">Only the provider's default model is allowed. Other model requests are blocked.</p>}
    {policy.modelAccess === "all" && <p className="help">Allow all models returned by the provider, including newly added models. Discovery must succeed; cached catalogs expire after five minutes.</p>}
    <div className="row">
      <button type="button" className="secondary" disabled={loading || !provider} onClick={() => void load()}>{loading ? "Loading models…" : policy.modelAccess === "selected" ? "Load models" : "Check connection"}</button>
      {checked && <button type="button" className="secondary" disabled={loading} onClick={() => void load(true)}>Refresh models</button>}
    </div>
    {error && <div className="error" role="alert">{error}</div>}
    {policy.modelAccess === "selected" && <>
      <label>Search models<input type="search" value={search} onChange={event => setSearch(event.target.value)}/></label>
      <div className="row">
        <button type="button" className="secondary" onClick={() => onChange({ ...policy, allowedModels: [...new Set([...policy.allowedModels, ...choices])] })}>Select all visible</button>
        <button type="button" className="secondary" onClick={() => onChange({ ...policy, allowedModels: [] })}>Clear</button>
      </div>
      <fieldset className="model-choices"><legend>Enabled models</legend>{choices.map(model => <div className="model-choice" key={model}>
        <label><input type="checkbox" aria-label={model} checked={policy.allowedModels.includes(model)} onChange={event => onChange({ ...policy, allowedModels: event.target.checked ? [...policy.allowedModels, model] : policy.allowedModels.filter(item => item !== model) })}/>{model}</label>
        <code>{multiple ? `${provider?.prefix}/${model}` : model}</code>
        <button type="button" className="copy" aria-label={`Copy model ${model}`} onClick={() => void navigator.clipboard.writeText(multiple ? `${provider?.prefix}/${model}` : model)}>Copy</button>
      </div>)}</fieldset>
      <label className="checkbox-label"><input type="checkbox" checked={blockAll} onChange={event => onBlock(event.target.checked)}/>Intentionally block all models</label>
      {!policy.allowedModels.length && !blockAll && <p className="help">Choose at least one model, or explicitly block all models.</p>}
    </>}
    <p className="help">{policy.modelAccess === "selected" ? `${policy.allowedModels.length} models enabled` : policy.modelAccess === "defaultOnly" ? `Model ID: ${multiple ? `${provider?.prefix}/` : ""}${provider?.defaultModel ?? "Unavailable"}` : "All discovered models enabled"}</p>
  </section>;
}

export default function ApplicationDialog({ app, providers, onSave, onClose }: {
  app: Partial<Application>; providers: Provider[]; onSave: (input: ConnectionInput) => Promise<void>; onClose: () => void;
}) {
  const initial = connectionProviders(app);
  const [name, setName] = useState(app.name ?? ""), [single, setSingle] = useState(initial[0]?.providerId ?? "");
  const [multiple, setMultiple] = useState(initial.length > 1), [selected, setSelected] = useState(initial.map(binding => binding.providerId));
  const [policies, setPolicies] = useState<Record<string, ApplicationProvider>>(Object.fromEntries(initial.map(binding => [binding.providerId, binding])));
  const [defaultPolicy, setDefaultPolicy] = useState<ApplicationProvider>({ providerId: "", modelAccess: app.modelAccess ?? "defaultOnly", allowedModels: app.allowedModels ?? [] });
  const [search, setSearch] = useState(""), [loading, setLoading] = useState(false), [saving, setSaving] = useState(false), [error, setError] = useState("");
  const [blocked, setBlocked] = useState<Set<string>>(() => new Set(initial.filter(binding => binding.modelAccess === "selected" && !binding.allowedModels.length).map(binding => binding.providerId)));
  const block = (id: string, value: boolean) => setBlocked(previous => { const next = new Set(previous); if (value) next.add(id); else next.delete(id); return next; });
  const effective = providers.find(provider => provider.id === single) ?? (single ? undefined : providers.find(provider => provider.isDefault) ?? providers[0]);
  const policy = (id: string): ApplicationProvider => policies[id] ?? { providerId: id, modelAccess: "defaultOnly", allowedModels: [] };
  const changePolicy = (binding: ApplicationProvider) => setPolicies(previous => ({ ...previous, [binding.providerId]: binding }));
  const enableMultiple = () => {
    if (!single && effective) {
      changePolicy({ ...defaultPolicy, providerId: effective.id });
      if (blocked.has("")) block(effective.id, true);
    }
    setSelected(single ? [single] : effective ? [effective.id] : []); setMultiple(true);
  };
  const submit = async (event: React.FormEvent) => {
    event.preventDefault(); setError("");
    if (multiple && !selected.length) { setError("Select at least one provider"); return; }
    const bindings = multiple ? selected.map(policy) : single ? [policy(single)] : [];
    const first = bindings[0] ?? defaultPolicy;
    if ((bindings.length ? bindings : [defaultPolicy]).some(binding => binding.modelAccess === "selected" && !binding.allowedModels.length && !blocked.has(binding.providerId))) {
      setError("Choose at least one model for each provider, or explicitly block all models");
      return;
    }
    const removed = initial.filter(binding => !bindings.some(item => item.providerId === binding.providerId));
    if (removed.length && !confirm("Removing providers changes the models available to this application. Continue?")) return;
    setSaving(true);
    try { await onSave({ name: name.trim(), providerId: bindings.length === 1 ? first.providerId : null, modelAccess: first.modelAccess, allowedModels: first.modelAccess === "selected" ? first.allowedModels : [], providers: bindings.map(binding => ({ ...binding, allowedModels: binding.modelAccess === "selected" ? binding.allowedModels : [] })) }); }
    catch (error) { setError(String(error)); }
    finally { setSaving(false); }
  };
  return <form onSubmit={event => void submit(event)}>
    <label>Application name<input autoFocus required value={name} onChange={event => setName(event.target.value)} placeholder="e.g. OpenCode"/></label>
    {!multiple ? <>
      <label>Provider<select disabled={loading} value={single} onChange={event => { setSingle(event.target.value); if (!event.target.value) setDefaultPolicy(previous => ({ ...previous, allowedModels: [] })); }}>
        <option value="">Use default provider</option>{providers.map(provider => <option key={provider.id} value={provider.id}>{provider.name} [{provider.prefix}]</option>)}
        {single && !effective && <option value={single}>Unavailable provider</option>}
      </select></label>
      <button type="button" className="secondary" onClick={enableMultiple}>Add another provider</button>
      <ModelPolicy key={single} provider={effective} policy={single ? policy(single) : defaultPolicy} onChange={single ? changePolicy : setDefaultPolicy} blockAll={blocked.has(single)} onBlock={value => block(single, value)} onLoading={setLoading}/>
    </> : <>
      <label>Search providers<input type="search" value={search} onChange={event => setSearch(event.target.value)}/></label>
      <fieldset className="provider-choices"><legend>Providers</legend>{providers.filter(provider => `${provider.name} ${provider.prefix}`.toLowerCase().includes(search.toLowerCase())).map(provider => <label className="checkbox-label" key={provider.id}>
        <input type="checkbox" checked={selected.includes(provider.id)} onChange={event => setSelected(previous => event.target.checked ? [...previous, provider.id] : previous.filter(id => id !== provider.id))}/>{provider.name} <code>{provider.prefix}/</code>
      </label>)}</fieldset>
      {selected.length > 1 && <div className="instruction">Multiple providers require prefix/model IDs. Existing unprefixed client model names must be updated. Requests without a model are rejected.</div>}
      {selected.map(id => {
        const provider = providers.find(item => item.id === id);
        return provider ? <ModelPolicy key={id} provider={provider} policy={policy(id)} onChange={changePolicy} blockAll={blocked.has(id)} onBlock={value => block(id, value)} multiple={selected.length > 1} automatic/> : <div key={id} className="error">A provider is unavailable. <button type="button" onClick={() => setSelected(previous => previous.filter(item => item !== id))}>Remove unavailable provider</button></div>;
      })}
      <p className="help">{selected.length} providers selected</p>
      <button type="button" className="secondary" onClick={() => { setSingle(selected[0] ?? ""); setMultiple(false); }}>Use a single provider</button>
    </>}
    {error && <div role="alert" className="error">{error}</div>}
    <p className="help">A unique port and secure API key are generated automatically.</p>
    <div className="actions"><button type="button" className="secondary" onClick={onClose}>Cancel</button><button type="submit" disabled={saving} className="primary">{saving ? "Saving…" : app.id ? "Save changes" : "Create application"}</button></div>
  </form>;
}
