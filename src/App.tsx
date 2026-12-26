import { useCallback, useEffect, useRef, useState } from "react";
import { Activity, AppWindow, BarChart3, Box, Check, Copy, KeyRound, Plus, Power, RefreshCw, Search, Server, Settings as SettingsIcon, Trash2, X } from "lucide-react";
import { Link, NavLink, Route, Routes } from "react-router-dom";
import { api } from "./api";
import type { Application, CredentialStorageStatus, DashboardStats, Provider, ProviderKind, ProviderStatus, ProviderUsage } from "./types";
import CredentialStorageDrawer, { openCredentialStorage, storageLabel, type DrawerRequest } from "./CredentialStorageDrawer";
import SettingsPage from "./SettingsPage";
import ApplicationDialog, { type ConnectionInput } from "./ApplicationDialog";
import { connectionModelIds, connectionProviders, suggestedPrefix } from "./providerModels";
import ProviderStatsPage from "./ProviderStatsPage";
import ApplicationStatsPage from "./ApplicationStatsPage";

const providerDefaults: Record<ProviderKind, { url: string; model: string; hint: string }> = {
  openai: { url: "https://api.openai.com/v1", model: "gpt-4o-mini", hint: "Create a secret key in platform.openai.com/api-keys." },
  anthropic: { url: "https://api.anthropic.com/v1", model: "claude-3-5-sonnet-latest", hint: "Create a key in the Anthropic Console under Settings → API Keys." },
  google: { url: "https://generativelanguage.googleapis.com/v1beta", model: "gemini-2.0-flash", hint: "Get a Gemini API key from Google AI Studio." },
  azure: { url: "https://YOUR-RESOURCE.openai.azure.com", model: "deployment-name", hint: "Use the endpoint and key from Azure AI Foundry. Model must be your deployment name." },
  aws: { url: "https://bedrock-runtime.us-east-1.amazonaws.com/openai/v1", model: "openai.gpt-oss-20b-1:0", hint: "Create a long-term Amazon Bedrock API key in the AWS console and choose the endpoint region you use." },
  openrouter: { url: "https://openrouter.ai/api/v1", model: "openai/gpt-4o-mini", hint: "Create a key at openrouter.ai/settings/keys." },
  deepseek: { url: "https://api.deepseek.com/v1", model: "deepseek-flash", hint: "Create a key in platform.deepseek.com/api_keys." },
  ollama: { url: "http://localhost:11434/v1", model: "llama3.2", hint: "Ollama runs locally and does not require an API key." },
  compatible: { url: "http://localhost:11434/v1", model: "", hint: "Enter an OpenAI-compatible /v1 base URL. The key may be empty for local services." },
};

const providerNeedsKey = (kind: ProviderKind) => kind !== "ollama" && kind !== "compatible";

function Layout() {
  const [version, setVersion] = useState("Loading version…");
  const [credentialStatus, setCredentialStatus] = useState<CredentialStorageStatus>();
  const [drawerRequest, setDrawerRequest] = useState<DrawerRequest>();
  useEffect(() => { api.version().then(value => setVersion(`Version ${value}`)).catch(() => setVersion("Version unavailable")); }, []);
  useEffect(() => {
    const refresh = () => { void api.credentialStorageStatus().then(setCredentialStatus).catch(() => setCredentialStatus(undefined)); };
    const open = (event: Event) => setDrawerRequest((event as CustomEvent<DrawerRequest>).detail ?? { mode: "overview", returnToProvider: false });
    refresh(); const timer = window.setInterval(refresh, 60000);
    window.addEventListener("credential-status-changed", refresh); window.addEventListener("open-credential-storage", open);
    return () => { window.clearInterval(timer); window.removeEventListener("credential-status-changed", refresh); window.removeEventListener("open-credential-storage", open); };
  }, []);
  return <div className="shell">
    <aside>
      <div className="brand"><div className="brand-mark"><Box size={20}/></div><div><b>agenthub</b><small>AI gateway</small></div></div>
      <nav>
        <NavLink to="/"><BarChart3/>Overview</NavLink>
        <NavLink to="/applications"><AppWindow/>Applications</NavLink>
        <NavLink to="/providers"><Server/>Providers</NavLink>
        <NavLink to="/logs"><Activity/>Request logs</NavLink>
        <NavLink to="/settings"><SettingsIcon/>Settings</NavLink>
      </nav>
      <button className={`secure credential-trigger ${credentialStatus && credentialStatus.state !== "available" && credentialStatus.state !== "unknown" ? "credential-warning" : ""}`} onClick={() => setDrawerRequest({ mode: "overview", returnToProvider: false })} aria-label={`Credential storage: ${storageLabel(credentialStatus)}`}><KeyRound/><span><b>Credential storage</b><small>{storageLabel(credentialStatus)}</small></span></button>
      <div className="app-version">{version}</div>
    </aside>
    <main><Routes><Route path="/" element={<Dashboard/>}/><Route path="/applications" element={<Applications/>}/><Route path="/applications/:id/stats" element={<ApplicationStatsPage/>}/><Route path="/providers" element={<Providers/>}/><Route path="/providers/:id/stats" element={<ProviderStatsPage/>}/><Route path="/logs" element={<Logs/>}/><Route path="/settings" element={<SettingsPage/>}/></Routes></main>
    {drawerRequest && <CredentialStorageDrawer status={credentialStatus} request={drawerRequest} onClose={() => setDrawerRequest(undefined)} onStatus={setCredentialStatus}/>}
  </div>;
}

const Header = ({ title, subtitle, action }: { title: string; subtitle: string; action?: React.ReactNode }) => <header><div><h1>{title}</h1><p>{subtitle}</p></div>{action}</header>;
const Empty = ({ icon: Icon, title, text }: { icon: typeof Server; title: string; text: string }) => <div className="empty"><Icon/><h3>{title}</h3><p>{text}</p></div>;
const ErrorBox = ({ message }: { message: string }) => message ? <div className="error">{message}</div> : null;
const number = (value: number) => new Intl.NumberFormat().format(value);
const formatDate = (value: string) => value.slice(0, 10);
const formatDuration = (milliseconds: number) => {
  if (milliseconds < 1_000) return `${Math.round(milliseconds)}ms`;
  const seconds = Math.round(milliseconds / 1_000);
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60), remainder = seconds % 60;
  return remainder ? `${minutes}m ${remainder}s` : `${minutes}m`;
};

function Dashboard() {
  const [stats, setStats] = useState<DashboardStats>();
  const [error, setError] = useState("");
  useEffect(() => { api.stats().then(setStats).catch(e => setError(String(e))); }, []);
  const cards = [
    ["Requests", number(stats?.requests ?? 0), Activity],
    ["Success rate", `${(stats?.successRate ?? 0).toFixed(1)}%`, Check],
    ["Input tokens", number(stats?.tokensIn ?? 0), BarChart3],
    ["Output tokens", number(stats?.tokensOut ?? 0), BarChart3],
    ["Avg. duration", formatDuration(stats?.averageDurationMs ?? 0), Server],
    ["P95 duration", formatDuration(stats?.p95DurationMs ?? 0), Activity],
  ] as const;
  const peak = Math.max(1, ...stats?.daily.map(item => item.requests) ?? []);
  return <><Header title="Overview" subtitle="Your AI gateway at a glance"/><ErrorBox message={error}/><section className="metrics">{cards.map(([label,value,Icon]) => <article className="metric" key={label}><div><span>{label}</span><strong>{value}</strong></div><Icon/></article>)}</section>{stats?.daily.length ? <section className="panel trend"><div className="panel-title"><div><h2>30-day traffic</h2><p>Requests per day</p></div></div><div className="bars">{stats.daily.map(day => <div key={day.day} title={`${day.day}: ${day.requests}`}><span style={{height: day.requests ? `${Math.max(8, day.requests / peak * 100)}%` : 0}}/><small>{day.day.slice(5)}</small></div>)}</div></section> : null}<section className="panel"><div className="panel-title"><div><h2>Recent requests</h2><p>Latest traffic across all applications</p></div></div>{stats?.recent.length ? <RequestTable rows={stats.recent}/> : <Empty icon={Activity} title="No requests yet" text="Requests made through an application will appear here."/>}</section></>;
}

function Applications() {
  const [items, setItems] = useState<Application[]>([]), [providers, setProviders] = useState<Provider[]>([]), [editing, setEditing] = useState<Partial<Application>>(), [error, setError] = useState("");
  const reload = useCallback(() => Promise.all([api.applications(), api.providers()]).then(([a,p]) => { setItems(a); setProviders(p); }).catch(e => setError(String(e))), []);
  useEffect(() => { void reload(); }, [reload]);
  const [preview, setPreview] = useState<Application>();
  const save = async (connection: ConnectionInput) => { const saved = await api.saveApplication({ ...editing, ...connection }); setEditing(undefined); await reload(); if (saved) setPreview(saved); };
  const remove = async (id: string) => { if (confirm("Delete this application and stop its local endpoint?")) { await api.deleteApplication(id); await reload(); } };
  const update = async (application: Application) => { try { await api.saveApplication(application); await reload(); } catch(e) { setError(String(e)); } };
  const regenerate = async (id: string) => { if (confirm("Regenerate this key? Existing client configuration will stop working.")) { try { await api.regenerateKey(id); await reload(); } catch(e) { setError(String(e)); } } };
  return <><Header title="Applications" subtitle="Dedicated, authenticated endpoints for your tools" action={<button className="primary" onClick={() => setEditing({})}><Plus/>Add application</button>}/><ErrorBox message={error}/><div className="cards">{items.map(app => <article className="app-card" key={app.id}><div className="row"><div className="app-icon"><AppWindow/></div><div className="grow"><h3>{app.name}</h3><span className={app.enabled ? "status good" : "status"}>{app.enabled ? "Running" : "Stopped"}</span></div><Link className="icon" to={`/applications/${encodeURIComponent(app.id)}/stats`} aria-label={`Statistics for ${app.name}`} title="Application statistics"><BarChart3/></Link><button className="icon" aria-label={app.enabled ? "Stop" : "Start"} title={app.enabled ? "Stop endpoint" : "Start endpoint"} onClick={() => void update({...app, enabled: !app.enabled})}><Power/></button><button className="icon danger" aria-label="Delete" onClick={() => void remove(app.id)}><Trash2/></button></div><dl><div><dt>Base URL</dt><dd><code>http://localhost:{app.port}/v1</code><CopyButton value={`http://localhost:${app.port}/v1`}/></dd></div><div><dt>API key</dt><dd><code>{app.apiKey.slice(0, 8)}••••••••</code><CopyButton value={app.apiKey}/><button className="copy" aria-label="Regenerate key" title="Regenerate key" onClick={() => void regenerate(app.id)}><RefreshCw/></button></dd></div><div><dt>Providers</dt><dd>{connectionProviders(app).length ? connectionProviders(app).map(binding => { const provider = providers.find(item => item.id === binding.providerId); return provider ? `${provider.name} [${provider.prefix}]` : "Unavailable provider"; }).join(", ") : "Default provider"}</dd></div><div><dt>Models</dt><dd>{connectionModelIds(app, providers).join(", ") || "No models enabled"}</dd></div></dl><div className="row"><button className="secondary full" onClick={() => setEditing(app)}>Edit connection</button><button className="secondary" onClick={() => setPreview(app)}>Configure client</button></div></article>)}</div>{!items.length && <Empty icon={AppWindow} title="Connect your first application" text="Each application receives an isolated port and API key."/>}{editing && <Modal title={editing.id ? "Edit application" : "Add application"} onClose={() => setEditing(undefined)}><ApplicationDialog app={editing} providers={providers} onClose={() => setEditing(undefined)} onSave={save}/></Modal>}{preview && <ClientConfiguration app={preview} providers={providers} onClose={() => setPreview(undefined)}/>}</>;
}

function ClientConfiguration({ app, providers, onClose }: { app: Application; providers: Provider[]; onClose: () => void }) {
  const models = connectionModelIds(app, providers);
  const [model, setModel] = useState(models[0] ?? "");
  const config = JSON.stringify({ baseURL: `http://localhost:${app.port}/v1`, apiKey: app.apiKey, model }, null, 2);
  return <Modal title={`Configure ${app.name}`} onClose={onClose}>
    <p className="help">Use this OpenAI-compatible endpoint in your client. This configuration includes your application API key; keep it private.</p>
    <label>Client model<select disabled={!models.length} value={model} onChange={event => setModel(event.target.value)}>{!models.length && <option value="">No models enabled</option>}{models.map(id => <option key={id} value={id}>{id}</option>)}</select></label>
    <pre className="client-config">{config}</pre><CopyButton value={config}/>
    <p className="help">For all-model policies, query /v1/models for the complete catalog. Endpoint and streaming support still depend on the provider.</p>
    <button className="secondary" onClick={onClose}>Done</button>
  </Modal>;
}

function Providers() {
  const [items, setItems] = useState<Provider[]>([]), [stats, setStats] = useState<ProviderUsage[]>([]), [editing, setEditing] = useState<Partial<Provider>>(), [error, setError] = useState("");
  const [statuses, setStatuses] = useState<ProviderStatus[]>([]), [providersLoaded, setProvidersLoaded] = useState(false), [statusesLoaded, setStatusesLoaded] = useState(false), [autoCheckEnabled, setAutoCheckEnabled] = useState<boolean>();
  const autoCheckStarted = useRef(false);
  const reloadStatuses = useCallback(async () => {
    const next = await api.providerStatuses();
    setStatuses(next);
    setStatusesLoaded(true);
    return next;
  }, []);
  const reload = useCallback(() => Promise.all([
    api.providers().then(providers => { setItems(providers); setProvidersLoaded(true); }),
    api.providerUsage().then(setStats),
    reloadStatuses(),
  ]).catch(e => setError(String(e))), [reloadStatuses]);
  useEffect(() => { void reload(); }, [reload]);
  useEffect(() => { const refresh = () => { void reload(); }; window.addEventListener("credential-storage-updated", refresh); return () => window.removeEventListener("credential-storage-updated", refresh); }, [reload]);
  useEffect(() => { void api.settings().then(snapshot => setAutoCheckEnabled(snapshot.active.autoCheckAvailability)).catch(() => setAutoCheckEnabled(false)); }, []);
  const check = useCallback(async (id: string, clearError = true) => {
    if (clearError) setError("");
    setStatuses(current => [...current.filter(status => status.providerId !== id), { providerId: id, state: "checking", checkedAt: current.find(status => status.providerId === id)?.checkedAt ?? null, httpStatus: null, detail: null }]);
    try { await api.checkProviderStatus(id); }
    catch { setError("The provider check could not be completed. If the provider was changed, check it again."); }
    finally { try { await reloadStatuses(); } catch { setError("Could not load provider check status."); } }
  }, [reloadStatuses]);
  useEffect(() => {
    if (!providersLoaded || !statusesLoaded || autoCheckEnabled === undefined || autoCheckStarted.current) return;
    autoCheckStarted.current = true;
    if (!autoCheckEnabled) return;
    const unchecked = items.filter(provider => !statuses.some(status => status.providerId === provider.id)).map(provider => provider.id);
    let next = 0;
    const worker = async () => {
      while (next < unchecked.length) {
        const id = unchecked[next++];
        await check(id, false);
      }
    };
    void Promise.all(Array.from({ length: Math.min(2, unchecked.length) }, worker));
  }, [autoCheckEnabled, check, items, providersLoaded, statuses, statusesLoaded]);
  const checking = statuses.some(status => status.state === "checking");
  useEffect(() => {
    if (!checking) return;
    const timer = window.setInterval(() => { void reloadStatuses().catch(() => setError("Could not load provider check status.")); }, 2000);
    return () => window.clearInterval(timer);
  }, [checking, reloadStatuses]);
  const [applications, setApplications] = useState<Application[]>([]);
  useEffect(() => { void api.applications().then(setApplications).catch(e => setError(String(e))); }, []);
  const affected = (id: string) => applications.filter(app => connectionProviders(app).some(binding => binding.providerId === id) || (!connectionProviders(app).length && items.find(provider => provider.id === id)?.isDefault));
  const remove = async (id: string) => { const names = affected(id).map(app => app.name).join(", "); if (confirm(`Delete this provider?${names ? ` Affected applications: ${names}. Explicit connections will need this provider removed or replaced; they will not silently fall back.` : ""} Connections following the global default will follow the next default.`)) { try { await api.deleteProvider(id); await reload(); } catch(e) { setError(String(e)); } } };
  return <><Header title="Providers" subtitle="Manage credentials and model endpoints" action={<button className="primary" onClick={() => setEditing({})}><Plus/>Add provider</button>}/><ErrorBox message={error}/>
    {items.length > 0 && applications.length === 0 && <div className="instruction">Next, give your AI tool a connection to Agenthub. <Link to="/applications">Connect an application</Link></div>}
    <p className="help provider-check-help">Auto check availability in Settings controls first-visit and after-save checks. Each check sends a short request and may use tokens or incur charges. Use the refresh icon for a manual check at any time. Checks do not test client connections, other models, or streaming.</p><div className="provider-list">{items.map(p => { const usage = stats.find(item => item.providerId === p.id); return <article key={p.id}><div className="provider-logo">{p.name.slice(0,2).toUpperCase()}</div><div className="provider-details grow"><div className="row provider-heading"><h3>{p.name}</h3><code className="badge">{p.prefix}/</code>{p.isDefault && <span className="badge">Default</span>}<ProviderCheck provider={p} status={statuses.find(status => status.providerId === p.id)} onCheck={() => void check(p.id)}/></div><p>{p.kind} · {p.prefix}/{p.defaultModel}</p><small>{p.baseUrl}</small></div><dl className="provider-stats"><div><dt>Total tokens</dt><dd>{number(usage?.totalTokens ?? 0)}</dd></div><div title={usage ? `Billing period: ${usage.periodStart} – ${usage.periodEnd} (UTC)` : undefined}><dt>Month tokens</dt><dd>{number(usage?.monthTokens ?? 0)}</dd></div></dl><div className="provider-actions"><span className={p.credentialState === "inaccessible" ? "status warn" : p.hasSecret || !providerNeedsKey(p.kind) ? "status good" : "status warn"}>{p.credentialState === "inaccessible" ? "Storage unavailable" : p.hasSecret ? "Key configured" : providerNeedsKey(p.kind) ? "No key" : "Local"}</span>{!p.isDefault && <button className="secondary" onClick={() => void api.setDefaultProvider(p.id).then(reload)}>Make default</button>}<Link className="icon" to={`/providers/${encodeURIComponent(p.id)}/stats`} aria-label={`Statistics for ${p.name}`} title="Provider statistics"><BarChart3/></Link><button className="icon" aria-label="Edit" onClick={() => setEditing(p)}><SettingsIcon/></button><button className="icon danger" aria-label="Delete" onClick={() => void remove(p.id)}><Trash2/></button></div></article>; })}</div>{!items.length && <Empty icon={Server} title="Add your first provider" text="Connect OpenAI, Anthropic, Google, Azure, AWS, OpenRouter, DeepSeek, Ollama, or any compatible endpoint."/>}{editing && <ProviderDialog provider={editing} providers={items} affected={editing.id ? affected(editing.id).map(app => app.name) : []} onClose={() => setEditing(undefined)} onSave={async p => { const saved = await api.saveProvider(p); setEditing(undefined); await reload(); if (autoCheckEnabled) void check(saved.id); }}/>}</>;
}

function relativeCheckTime(checkedAt: string) {
  const elapsedSeconds = Math.round((Date.now() - new Date(checkedAt).getTime()) / 1000);
  const absoluteSeconds = Math.abs(elapsedSeconds);
  const [unit, secondsPerUnit] = absoluteSeconds < 60
    ? ["second", 1] as const
    : absoluteSeconds < 3600
      ? ["minute", 60] as const
      : absoluteSeconds < 86400
        ? ["hour", 3600] as const
        : absoluteSeconds < 2_592_000
          ? ["day", 86400] as const
          : absoluteSeconds < 31_536_000
            ? ["month", 2_592_000] as const
            : ["year", 31_536_000] as const;
  return new Intl.RelativeTimeFormat(undefined, { numeric: "always" }).format(
    -Math.round(elapsedSeconds / secondsPerUnit),
    unit as Intl.RelativeTimeFormatUnit,
  );
}

function ProviderCheck({ provider, status, onCheck }: { provider: Provider; status?: ProviderStatus; onCheck: () => void }) {
  const state = status?.state;
  return <div className="provider-check">
    {state && <span role="status" className={`status ${state === "passed" ? "good" : state === "failed" ? "warn" : ""}`}>{state === "passed" ? "Available" : state === "failed" ? "Needs attention" : "Checking…"}</span>}
    {status?.checkedAt && state !== "checking" && <time className="provider-check-time" dateTime={status.checkedAt} title={new Date(status.checkedAt).toLocaleString()}>{relativeCheckTime(status.checkedAt)}</time>}
    {state !== "checking" && <button className="icon provider-check-refresh" onClick={onCheck} aria-label={`Check ${provider.name} now`} title={`Check ${provider.name} now`}><RefreshCw/></button>}
    {state === "failed" && <details><summary>Check details</summary><p>{status?.httpStatus ? `HTTP ${status.httpStatus}. ` : ""}{status?.detail}</p></details>}
  </div>;
}

function ProviderDialog({ provider, providers, affected, onClose, onSave }: { provider: Partial<Provider>; providers: Provider[]; affected: string[]; onClose: () => void; onSave: (p: Omit<Provider,"hasSecret"> & { apiKey?: string }) => Promise<void> }) {
  const initialKind = provider.kind ?? "openai";
  const [kind, setKind] = useState<ProviderKind>(initialKind), [name, setName] = useState(provider.name ?? "OpenAI"), [url, setUrl] = useState(provider.baseUrl ?? providerDefaults[initialKind].url), [model, setModel] = useState(provider.defaultModel ?? providerDefaults[initialKind].model), [keyEntered, setKeyEntered] = useState(false), [models, setModels] = useState<string[]>([]), [loadingModels, setLoadingModels] = useState(false), [modelError, setModelError] = useState("");
  const [prefix, setPrefix] = useState(provider.prefix ?? suggestedPrefix(initialKind, provider.name ?? "OpenAI", providers, provider.id)), [saveError, setSaveError] = useState(""), [checked, setChecked] = useState(false);
  const keyInput = useRef<HTMLInputElement>(null);
  const [storage, setStorage] = useState<CredentialStorageStatus>();
  const [credential, setCredential] = useState({ hasSecret: provider.hasSecret, state: provider.credentialState });
  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const next = await api.credentialStorageStatus();
        if (!active) return;
        setStorage(next);
        if (next?.state === "available") setSaveError("");
        if (provider.id) {
          const providers = await api.providers();
          const saved = providers.find(item => item.id === provider.id);
          if (active && saved) setCredential({ hasSecret: saved.hasSecret, state: saved.credentialState });
        }
      } catch { /* Keep the last known status; a save reports actionable errors. */ }
    };
    void refresh();
    window.addEventListener("credential-storage-updated", refresh);
    return () => { active = false; window.removeEventListener("credential-storage-updated", refresh); };
  }, [provider.id]);
  const storageUnavailable = credential.state === "inaccessible" || Boolean(storage && storage.state !== "available" && storage.state !== "unknown");
  const changeKind = (next: ProviderKind) => { const nextName = next === "compatible" ? "Custom provider" : next[0].toUpperCase() + next.slice(1); setKind(next); setName(nextName); setPrefix(suggestedPrefix(next, nextName, providers, provider.id)); setUrl(providerDefaults[next].url); setModel(providerDefaults[next].model); setModels([]); setModelError(""); setChecked(false); };
  const value = () => ({ id: provider.id ?? "", name: name.trim(), kind, prefix, baseUrl: url.replace(/\/$/, ""), defaultModel: model.trim(), isDefault: provider.isDefault ?? false, apiKey: keyInput.current?.value || undefined });
  const loadModels = async (refresh?: boolean) => { setLoadingModels(true); setModelError(""); setChecked(false); try { setModels(await api.providerModels(value(), refresh)); setChecked(true); } catch(e) { setModelError(String(e)); } finally { setLoadingModels(false); } };
  const save = async () => {
    setSaveError(""); setModelError("");
    if (providers.some(item => item.id !== provider.id && item.prefix.toLowerCase() === prefix.toLowerCase())) { setSaveError("This prefix is already used by another provider"); return; }
    if (provider.prefix && prefix !== provider.prefix && !confirm(`Changing ${provider.prefix}/ to ${prefix}/ breaks existing prefixed model IDs.${affected.length ? ` Affected applications: ${affected.join(", ")}.` : ""} Continue?`)) return;
    try { await onSave(value()); } catch(error) {
      setSaveError(String(error));
      try { setStorage(await api.credentialStorageStatus()); } catch { /* Retain the save error. */ }
    }
  };
  return <Modal title={provider.id ? "Edit provider" : "Add provider"} onClose={onClose}><form onSubmit={e => { e.preventDefault(); void save(); }}>
    <div className="two"><label>Provider type<select value={kind} onChange={e => changeKind(e.target.value as ProviderKind)}>{Object.keys(providerDefaults).map(k => <option key={k} value={k}>{k[0].toUpperCase()+k.slice(1)}</option>)}</select></label><label>Display name<input required value={name} onChange={e => setName(e.target.value)}/></label></div>
    <label>Model prefix<input required pattern="[a-z0-9][a-z0-9-]*" maxLength={64} value={prefix} onChange={event => setPrefix(event.target.value)}/></label>
    <p className="help">Public model ID: <code>{prefix}/{model || "model-id"}</code>. Unique across providers; lowercase letters, digits and hyphens.</p>
    {provider.prefix && prefix !== provider.prefix && <div className="instruction">Changing this prefix breaks existing prefixed model names. {affected.length} application connections affected.</div>}
    <label>Base URL<input required type="url" value={url} onChange={e => { setUrl(e.target.value); setChecked(false); }}/></label>
    <label>API key<input required={!credential.hasSecret && credential.state !== "inaccessible" && providerNeedsKey(kind)} type="password" ref={keyInput} onChange={e => { setKeyEntered(Boolean(e.target.value)); setChecked(false); }} placeholder={credential.state === "inaccessible" ? "Storage unavailable; leave blank to keep existing key" : credential.hasSecret ? "Leave blank to keep existing key" : providerNeedsKey(kind) ? "Paste API key" : "Optional"}/></label>
    {(providerNeedsKey(kind) || keyEntered) && <div className="provider-storage-help"><p className="help">{storage?.backend === "localVault" ? "Keys are saved in your password-protected local vault." : "Keys are saved securely in your OS keyring by default."} {storage && storageLabel(storage)}</p><button className="secondary" type="button" onClick={() => openCredentialStorage()}>Change storage</button></div>}
    <label>Default model<input required list="provider-models" value={model} onChange={e => setModel(e.target.value)}/><datalist id="provider-models">{models.map(item => <option key={item} value={item}/>)}</datalist></label>
    <div className="row"><button type="button" className="secondary" onClick={() => void loadModels()} disabled={loadingModels || (providerNeedsKey(kind) && !credential.hasSecret && !keyEntered)}>{loadingModels ? "Loading models…" : "Load models"}</button>{checked && <button type="button" className="secondary" onClick={() => void loadModels(true)}>Refresh models</button>}</div>
    <p role="status" className="help">{checked ? "Model catalog available · cached for up to 5 minutes" : "Connection not checked. Catalog availability does not guarantee model or endpoint access."}</p>
    <ErrorBox message={modelError || saveError}/>
    {storageUnavailable && (providerNeedsKey(kind) || keyEntered) && <div className="provider-storage-recovery">
      <p>Credential storage is locked or unavailable. Your provider details and entered key stay in this form while you fix it.</p>
      <div className="drawer-actions"><button type="button" className="secondary" onClick={() => openCredentialStorage()}>Retry access</button><button type="button" className="secondary" onClick={() => openCredentialStorage("help")}>Unlock help</button><button type="button" className="secondary" onClick={() => openCredentialStorage(storage?.vaultExists ? "unlock" : "create")}>Use a password-protected vault</button></div>
    </div>}
    <div className="instruction"><KeyRound/><span>{providerDefaults[kind].hint} Keys are stored in the selected credential storage.</span></div>
    <DialogActions onClose={onClose} label="Save provider"/>
  </form></Modal>;
}

function Logs() {
  const [stats, setStats] = useState<DashboardStats>();
  const [filter, setFilter] = useState("");
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!autoRefresh) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    const refresh = async () => {
      try {
        const next = await api.stats();
        if (active) { setStats(next); setError(""); }
      } catch (e) {
        if (active) setError(String(e));
      } finally {
        if (active) timer = setTimeout(() => void refresh(), 5_000);
      }
    };
    void refresh();
    return () => { active = false; clearTimeout(timer); };
  }, [autoRefresh]);
  const query = filter.trim().toLocaleLowerCase();
  const rows = stats?.recent.filter(row => !query || [formatDate(row.createdAt), row.application, row.provider, row.model, row.publicModel, row.endpoint, row.modality, row.status, row.tokensIn, row.tokensOut, row.accumulatedTokensIn, row.accumulatedTokensOut, row.errorType ?? ""].some(value => String(value).toLocaleLowerCase().includes(query))) ?? [];
  return <><Header title="Request logs" subtitle="Metadata for requests passing through agenthub" action={<button className="secondary" aria-pressed={autoRefresh} onClick={() => setAutoRefresh(!autoRefresh)}><RefreshCw/>{autoRefresh ? "Disable auto-refresh" : "Enable auto-refresh"}</button>}/><ErrorBox message={error}/><section className="panel"><div className="log-tools"><Search aria-hidden="true"/><label><span className="sr-only">Filter requests</span><input type="search" value={filter} onChange={event => setFilter(event.target.value)} placeholder="Filter requests…"/></label></div>{rows.length ? <RequestTable rows={rows} showAccumulated/> : stats?.recent.length ? <Empty icon={Search} title="No matching requests" text="Try a different filter."/> : <Empty icon={Activity} title="No request metadata" text="Status, latency, token usage, and model information will appear here."/>}</section></>;
}

function RequestTable({ rows, showAccumulated = false }: { rows: NonNullable<DashboardStats>["recent"]; showAccumulated?: boolean }) { return <div className="table-wrap"><table><thead><tr><th>Date</th><th>Application</th><th>Provider / model</th><th>Endpoint</th><th>Status</th><th>Tokens (in/out)</th>{showAccumulated && <th>Accumulated (in/out)</th>}<th>Duration</th></tr></thead><tbody>{rows.map(r => <tr key={r.id}><td>{formatDate(r.createdAt)}</td><td>{r.application}</td><td><b>{r.provider}</b><small title={`Upstream model: ${r.model}`}>{r.publicModel || r.model}</small></td><td><b>{r.modality || "unknown"}</b><small>{r.endpoint || "—"}</small></td><td><span className={r.status < 400 ? "status good" : "status warn"} title={r.errorType ?? undefined}>{r.status}</span></td><td>{number(r.tokensIn)} / {number(r.tokensOut)}</td>{showAccumulated && <td>{number(r.accumulatedTokensIn)} / {number(r.accumulatedTokensOut)}</td>}<td>{formatDuration(r.durationMs)}</td></tr>)}</tbody></table></div>; }
function Modal({ title, onClose, children }: { title: string; onClose: () => void; children: React.ReactNode }) { return <div className="modal-bg" onMouseDown={e => e.target === e.currentTarget && onClose()}><div className="modal" role="dialog" aria-modal="true" aria-label={title}><div className="modal-head"><h2>{title}</h2><button className="icon" aria-label="Close" onClick={onClose}><X/></button></div>{children}</div></div>; }
function DialogActions({ onClose, label }: { onClose: () => void; label: string }) { return <div className="actions"><button type="button" className="secondary" onClick={onClose}>Cancel</button><button className="primary" type="submit">{label}</button></div>; }
function CopyButton({ value }: { value: string }) { const [copied, setCopied] = useState(false); return <button className="copy" aria-label="Copy" onClick={() => { void navigator.clipboard.writeText(value); setCopied(true); setTimeout(() => setCopied(false), 1200); }}>{copied ? <Check/> : <Copy/>}</button>; }

export default function App() { return <Layout/>; }
