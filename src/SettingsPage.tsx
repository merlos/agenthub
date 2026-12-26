import { useCallback, useEffect, useState } from "react";
import { api } from "./api";
import type { Settings, SettingsValues } from "./types";

const equal = (a: SettingsValues, b: SettingsValues) => JSON.stringify(a) === JSON.stringify(b);
const shorter = (next: number, previous: number) => next > 0 && (previous === 0 || next < previous);

export default function SettingsPage() {
  const [snapshot, setSnapshot] = useState<Settings>();
  const [form, setForm] = useState<SettingsValues>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const load = useCallback(async () => {
    setBusy(true); setError("");
    try { const result = await api.settings(); setSnapshot(result); setForm({ ...result.saved }); setMessage(""); }
    catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  }, []);
  useEffect(() => { void load(); }, [load]);
  const change = <K extends keyof SettingsValues>(key: K, value: SettingsValues[K]) => setForm(current => ({ ...current!, [key]: value }));
  const dirty = Boolean(form && snapshot && !equal(form, snapshot.saved));
  const pending = Boolean(snapshot && !equal(snapshot.active, snapshot.saved));
  const storagePending = Boolean(snapshot && snapshot.savedDataDirectory !== snapshot.statisticsDirectory);
  const save = async (snapshot: Settings, form: SettingsValues) => {
    if (form.portStart > form.portEnd) { setError("The first port must not exceed the last port."); return; }
    if (!snapshot.saved.logConversations && form.logConversations && !confirm("Log prompts and conversations after restart? Prompts and responses may contain sensitive information and will be saved to disk.")) return;
    if ((shorter(form.conversationRetentionDays, snapshot.saved.conversationRetentionDays) || shorter(form.requestMetadataDays, snapshot.saved.requestMetadataDays)) && !confirm("Shorter retention can permanently delete older logs or statistics after restart. Continue?")) return;
    setBusy(true); setError(""); setMessage("");
    try { const result = await api.saveSettings(snapshot.revision, form); setSnapshot(result); setForm({ ...result.saved }); setMessage("Settings saved. Restart Agenthub to apply changes."); }
    catch (e) { setError(String(e)); }
    finally { setBusy(false); }
  };
  const browse = async () => {
    try { const directory = await api.chooseDirectory(); if (directory !== null) change("conversationLogDirectory", directory); }
    catch (e) { setError(`Could not choose a folder: ${String(e)}`); }
  };
  return <>
    <header><div><h1>Settings</h1><p>Configure Agenthub. Changes take effect after restarting.</p></div></header>
    {error && <div className="error" role="alert">{error}</div>}
    {message && <p role="status" className="settings-status">{message}</p>}
    {!form || !snapshot ? <button className="secondary" disabled={busy} onClick={() => void load()}>{busy ? "Loading…" : "Reload settings"}</button> : <form className="settings-form" onSubmit={event => { event.preventDefault(); void save(snapshot, form); }}>
      <section className="settings-card"><h2>Configuration file</h2><p>Changes are saved to this file; comments and other settings are preserved.</p><code>{snapshot.configPath}</code><p>Agenthub accepts connections from this computer only.</p>
        <h3>Active profile</h3><code>{snapshot.profileId}</code><p>The data folder selects the profile. To change it, edit <code>storage.data_directory</code> in this configuration file and restart with the same <code>--config</code> option. Settings continues to edit this file, not the new profile's database.</p>
        {storagePending && <div className="instruction"><strong>Data folder change requires restart.</strong> The next launch will use <code>{snapshot.savedDataDirectory}</code>. Existing data and credentials are not moved automatically.</div>}
        {pending && <div className="instruction"><strong>Restart required.</strong> The saved settings differ from those currently active. Automatic provider checks are currently {snapshot.active.autoCheckAvailability ? "enabled" : "disabled"}; conversation logging is {snapshot.active.logConversations ? "enabled" : "disabled"}.</div>}
      </section>
      <section className="settings-card"><h2>Server</h2>
        <div className="two"><label>First automatic port<input className="settings-port" type="number" required min="1" max="65535" step="1" value={form.portStart} onChange={e => change("portStart", e.target.valueAsNumber)}/></label><label>Last automatic port<input className="settings-port" type="number" required min="1" max="65535" step="1" value={form.portEnd} onChange={e => change("portEnd", e.target.valueAsNumber)}/></label></div>
        <p>These ports are used for new application connections. Existing connections keep their ports. A small or occupied range may leave no free ports.</p>
        <label htmlFor="request-timeout">Provider request timeout</label><div className="settings-number"><input id="request-timeout" className="settings-timeout" type="number" required min="1" max="31536000" step="1" value={form.requestTimeoutSeconds} aria-describedby="request-timeout-unit request-timeout-help" onChange={e => change("requestTimeoutSeconds", e.target.valueAsNumber)}/><span id="request-timeout-unit">seconds</span></div>
        <p id="request-timeout-help">How long to wait for a provider response. Local models generally need longer timeouts, especially when loading a model or running on slower hardware.</p>
        <label className="settings-checkbox"><input type="checkbox" checked={form.autoCheckAvailability} onChange={e => change("autoCheckAvailability", e.target.checked)}/> Auto check availability</label>
        <p>When enabled, Agenthub checks saved providers the first time you visit Providers each session, and after provider settings are saved. Checks send a short request and may use tokens or incur charges. This setting takes effect after restart.</p>
      </section>
      <section className="settings-card"><h2>Privacy</h2>
        <label className="settings-checkbox"><input type="checkbox" checked={form.logConversations} onChange={e => change("logConversations", e.target.checked)}/> Log prompts and conversations</label>
        <p><strong>Privacy warning:</strong> Prompts and responses may contain sensitive information and are saved in local JSONL files when logging is enabled. Logging is off by default. Enabling or disabling it takes effect only after restart.</p>
        <label>Conversation log directory<input type="text" value={form.conversationLogDirectory ?? ""} placeholder={snapshot.defaultConversationLogPath} onChange={e => change("conversationLogDirectory", e.target.value || null)}/></label>
        <div className="row settings-directory-actions"><button type="button" className="secondary" onClick={() => void browse()}>Browse…</button><button type="button" className="secondary" onClick={() => change("conversationLogDirectory", null)}>Use default</button></div>
        <p>Default: <code>{snapshot.defaultConversationLogPath}</code>. Use a dedicated folder: cleanup considers all .jsonl files in it. Changing folders does not move or delete existing logs. Agenthub creates the folder when logging; make sure the path is writable. It is not checked when saving. Relative paths are resolved from Agenthub’s working directory.</p>
        <label htmlFor="conversation-retention">How many days should conversation logs be kept?</label><div className="settings-number"><input id="conversation-retention" type="number" required min="0" max="1000000" step="1" value={form.conversationRetentionDays} aria-describedby="conversation-retention-unit conversation-retention-help" onChange={e => change("conversationRetentionDays", e.target.valueAsNumber)}/><span id="conversation-retention-unit">days</span></div>
        <p id="conversation-retention-help">0 means unlimited. Shorter retention can permanently delete older .jsonl files when a conversation is next logged.</p>
        <label htmlFor="rotation-size">Log rotation size</label><div className="settings-number"><input id="rotation-size" type="number" required min="1" max="1000000" step="1" value={form.conversationMaxFileMb} aria-describedby="rotation-size-unit rotation-size-help" onChange={e => change("conversationMaxFileMb", e.target.valueAsNumber)}/><span id="rotation-size-unit">MB</span></div>
        <p id="rotation-size-help">Starts a new log file after the current file reaches this approximate size. A single entry can exceed it.</p>
      </section>
      <section className="settings-card"><h2>Statistics</h2>
        <h3>Statistics folder</h3><p>Statistics and application and provider settings are stored in the <code>agenthub.db</code> database in this folder.</p><code className="settings-path">{snapshot.statisticsDirectory}</code>
        <p>This is the active data folder. It also holds the profile identity, instance lock, and default conversation logs.</p>
        <h3>Statistics data retention</h3>
        <label htmlFor="statistics-retention">How many days should statistics be kept?</label><div className="settings-number"><input id="statistics-retention" type="number" required min="0" max="1000000" step="1" value={form.requestMetadataDays} aria-describedby="statistics-retention-unit statistics-retention-help" onChange={e => change("requestMetadataDays", e.target.valueAsNumber)}/><span id="statistics-retention-unit">days</span></div>
        <p id="statistics-retention-help">0 means unlimited. Shorter retention can permanently delete older statistics at the next startup.</p>
      </section>
      {pending && <section className="settings-card"><h2>Currently active settings</h2><p>These remain in effect until Agenthub is restarted.</p><dl className="settings-active"><dt>Automatic ports</dt><dd>{snapshot.active.portStart}–{snapshot.active.portEnd}</dd><dt>Request timeout</dt><dd>{snapshot.active.requestTimeoutSeconds} seconds</dd><dt>Auto check availability</dt><dd>{snapshot.active.autoCheckAvailability ? "Enabled" : "Disabled"}</dd><dt>Conversation logging</dt><dd>{snapshot.active.logConversations ? "Enabled" : "Disabled"}</dd><dt>Conversation directory</dt><dd>{snapshot.active.conversationLogDirectory || snapshot.defaultConversationLogPath}</dd><dt>Conversation retention</dt><dd>{snapshot.active.conversationRetentionDays || "Unlimited"} {snapshot.active.conversationRetentionDays ? "days" : ""}</dd><dt>Rotation size</dt><dd>{snapshot.active.conversationMaxFileMb} MB</dd><dt>Statistics data retention</dt><dd>{snapshot.active.requestMetadataDays || "Unlimited"} {snapshot.active.requestMetadataDays ? "days" : ""}</dd></dl></section>}
      <div className="row settings-actions"><button className="primary" type="submit" disabled={busy || !dirty}>Save settings</button><button className="secondary" type="button" disabled={busy || !dirty} onClick={() => { setForm({ ...snapshot.saved }); setError(""); }}>Discard changes</button><button className="secondary" type="button" disabled={busy} onClick={() => { if (!dirty || confirm("Discard unsaved changes and reload the configuration file?")) void load(); }}>Reload from file</button></div>
    </form>}
  </>;
}
