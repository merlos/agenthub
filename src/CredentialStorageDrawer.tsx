import { useEffect, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Link } from "react-router-dom";
import { api } from "./api";
import type { CredentialStorageStatus } from "./types";
import "./credentialStorage.css";

const docsUrl = "https://merlos.github.io/agenthub/docs/guides/credential-storage/";
type Mode = "overview" | "create" | "unlock" | "reset";
export interface DrawerRequest { mode: Mode | "help"; returnToProvider: boolean }

export const credentialHelpUrl = (platform: string) => {
  const section = /win/i.test(platform) ? "windows" : /mac/i.test(platform) ? "macos" : /linux/i.test(platform) ? "linux" : "os-keyring-troubleshooting";
  return `${docsUrl}#${section}`;
};

export const openCredentialStorage = (mode: DrawerRequest["mode"] = "overview") =>
  window.dispatchEvent(new CustomEvent<DrawerRequest>("open-credential-storage", { detail: { mode, returnToProvider: true } }));

export const storageLabel = (status?: CredentialStorageStatus) => {
  if (!status) return "Credential storage · Not checked";
  const backend = status.backend === "localVault" ? "Local vault" : "OS keyring";
  const state = status.state === "available" ? (status.backend === "localVault" ? "Unlocked" : "Available") : status.state === "locked" ? "Locked" : status.state === "accessDenied" ? "Access denied or locked" : status.state === "unknown" ? "Not checked" : "Unavailable";
  return `${backend} · ${state}`;
};

export default function CredentialStorageDrawer({ status, onClose, onStatus, request }: { status?: CredentialStorageStatus; onClose: () => void; onStatus: (status: CredentialStorageStatus) => void; request?: DrawerRequest }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [mode, setMode] = useState<Mode>(request?.mode === "help" ? "overview" : request?.mode ?? "overview");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const helpUrl = credentialHelpUrl(navigator.platform);
  const help = async () => {
    try { if (import.meta.env.VITE_DEMO_MODE === "true") window.open(helpUrl, "_blank", "noopener,noreferrer"); else await openUrl(helpUrl); }
    catch { setError(`Could not open documentation. Visit ${helpUrl}`); }
  };
  useEffect(() => {
    const previouslyFocused = document.activeElement as HTMLElement | null;
    const returnTarget = request?.returnToProvider
      ? previouslyFocused?.closest("form")?.querySelector<HTMLButtonElement>('button[type="submit"]') ?? previouslyFocused
      : previouslyFocused;
    const element = dialog.current;
    element?.showModal();
    if (request?.mode === "help") void help();
    return () => { element?.close(); returnTarget?.focus(); };
    // The request is fixed for the lifetime of this drawer.
  }, []);
  const changeMode = (next: Mode) => { setError(""); setMessage(""); setMode(next); };
  const run = async (action: () => Promise<CredentialStorageStatus>, changed = true) => {
    setBusy(true); setError("");
    try {
      const next = await action(); onStatus(next); changeMode("overview");
      window.dispatchEvent(new Event("credential-storage-updated"));
      if (changed) {
        setMessage(next.backend === "localVault" && next.state === "available"
          ? "Vault unlocked. Add or save your provider keys. Your password is required after each restart."
          : "Credential storage updated.");
      } else setMessage("OS keyring access verified. You can save your provider now.");
    } catch (e) {
      setError(String(e));
      try { onStatus(await api.credentialStorageStatus()); } catch { /* retain last known status */ }
    } finally { setBusy(false); }
  };
  const submit = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    const password = String(values.get("password") ?? "");
    const confirmation = String(values.get("confirmation") ?? "");
    if (!password) { setError("A vault password is required."); return; }
    if ((mode === "create" || mode === "reset") && password !== confirmation) { setError("Passwords do not match."); return; }
    form.querySelectorAll<HTMLInputElement>('input[type="password"]').forEach(input => { input.value = ""; });
    if (mode === "unlock" || mode === "overview") void run(() => api.unlockLocalVault(password));
    else if (mode === "reset") {
      if (confirm("Reset the vault? All keys stored in it will be permanently lost. Provider settings and OS keyring entries will not be deleted.")) void run(() => api.createLocalVault(password, true));
    } else void run(() => api.createLocalVault(password, false));
  };
  return <dialog ref={dialog} className="credential-drawer" aria-modal="true" aria-labelledby="credential-heading" onCancel={event => { event.preventDefault(); if (!busy) onClose(); }}>
    <div className="drawer-heading"><h2 id="credential-heading">Credential storage</h2><button className="icon" type="button" aria-label="Close credential storage" disabled={busy} onClick={onClose}>×</button></div>
    {mode === "overview" ? <>
      <p role="status"><strong>{storageLabel(status)}</strong></p>
      {status?.detail && <p>{status.detail}</p>}
      {status?.backend === "osKeyring" ? <>
        <p>{status.state === "available" ? "Your OS keyring can be accessed. Save provider keys using this storage."
          : status.state === "unknown" ? "Check access when you need to save a provider key. No setup is needed for keyless local providers."
          : "Agenthub cannot access your OS keyring. Retry after unlocking it, or use a password-protected vault instead."}</p>
        <div className="drawer-actions"><button className="primary" disabled={busy} onClick={() => void run(() => api.verifyOsKeyring(), false)}>{busy ? "Checking…" : status.state === "unknown" ? "Check keyring" : status.state === "available" ? "Check again" : "Retry access"}</button><button className="secondary" disabled={busy} onClick={() => void help()}>Unlock help</button></div>
        <p className="help">Checking access may display an OS unlock or permission prompt.</p>
        <details><summary>Verification details</summary>
          <p>Read access: {status.readVerified ? "verified" : "not verified"}. Write access: {status.writeVerified ? "verified" : "not verified"}.</p>
          <p>Last checked: {status.checkedAt ?? "Not checked"}.</p>
          <p>Verification creates, reads, and removes a temporary test entry. It does not change provider keys.</p>
        </details>
        <h3>Alternative storage</h3><p>A password-protected vault works without an accessible OS keyring. You will need its password after each restart.</p>
        {status.vaultExists ? <button className="secondary" disabled={busy} onClick={() => changeMode("unlock")}>Unlock existing vault</button> : <button className="secondary" disabled={busy} onClick={() => changeMode("create")}>Use a password-protected vault</button>}
        {status.vaultExists && <details className="credential-recovery"><summary>Recovery options</summary><p>Forgot the vault password? Resetting permanently removes vault keys, not provider settings.</p><button className="secondary danger" disabled={busy} onClick={() => changeMode("reset")}>Reset vault</button></details>}
      </> : status?.backend === "localVault" ? <>
        {status.state !== "available" ? <>
          <p>Enter your vault password to use saved provider keys. You can still view statistics without unlocking.</p>
          <form onSubmit={submit}><label>Vault password<input autoFocus name="password" type="password" autoComplete="current-password" required/></label><button className="primary" type="submit" disabled={busy}>{busy ? "Please wait…" : "Unlock vault"}</button></form>
        </> : <>
          <p>Your vault is unlocked. It starts locked after each restart.</p>
          {!request?.returnToProvider && <Link className="primary" to="/providers" onClick={onClose}>Manage provider keys</Link>}
          <div className="drawer-actions"><button className="secondary" disabled={busy} onClick={() => void run(() => api.lockLocalVault())}>Lock vault</button></div>
        </>}
        <details><summary>Storage options</summary><p>Switching stores does not copy or delete keys.</p><button className="secondary" disabled={busy} onClick={() => { if (confirm("Switch to the OS keyring? Keys are not copied between stores. Your vault will be preserved.")) void run(() => api.selectOsKeyring()); }}>Switch to OS keyring</button></details>
        <details className="credential-recovery"><summary>Recovery options</summary><p>There is no password recovery. Reset only if you accept losing the keys stored in this vault.</p><button className="secondary danger" disabled={busy} onClick={() => changeMode("reset")}>Reset vault</button></details>
      </> : <p>Status is not available. Close and reopen this panel to retry.</p>}
    </> : <form onSubmit={submit}>
      <h3>{mode === "unlock" ? "Unlock local vault" : mode === "reset" ? "Reset local vault" : "Create local vault"}</h3>
      {mode !== "unlock" && <><p>Use a strong passphrase. There is no password recovery. If you forget it, reset the vault and obtain replacement API keys from your providers.</p><p>Keys are not copied from the OS keyring. Provider settings and application connections stay unchanged. Any key you are entering in the provider form stays there until you explicitly save it.</p></>}
      {mode === "reset" && <p><strong>Reset permanently removes all vault keys.</strong> Provider settings, application connections, and OS keyring entries are not deleted.</p>}
      <label>Vault password<input autoFocus name="password" type="password" autoComplete={mode === "unlock" ? "current-password" : "new-password"} required/></label>
      {mode !== "unlock" && <label>Confirm password<input name="confirmation" type="password" autoComplete="new-password" required/></label>}
      <div className="drawer-actions"><button className="primary" type="submit" disabled={busy}>{busy ? "Please wait…" : mode === "unlock" ? "Unlock and use vault" : mode === "reset" ? "Reset vault" : "Create and use vault"}</button><button type="button" className="secondary" disabled={busy} onClick={() => changeMode("overview")}>Back</button></div>
    </form>}
    {message && <p role="status">{message}</p>}
    {request?.returnToProvider && <button className="secondary" disabled={busy} onClick={onClose}>Return to provider</button>}
    {error && <div className="error" role="alert">{error}</div>}
  </dialog>;
}
