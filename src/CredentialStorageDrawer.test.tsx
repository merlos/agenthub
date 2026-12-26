import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import CredentialStorageDrawer, { credentialHelpUrl, storageLabel, type DrawerRequest } from "./CredentialStorageDrawer";
import type { CredentialStorageStatus } from "./types";

const mocks = vi.hoisted(() => ({ verify: vi.fn(), create: vi.fn(), unlock: vi.fn(), lock: vi.fn(), select: vi.fn(), status: vi.fn(), open: vi.fn() }));
vi.mock("./api", () => ({ api: { verifyOsKeyring: mocks.verify, createLocalVault: mocks.create, unlockLocalVault: mocks.unlock, lockLocalVault: mocks.lock, selectOsKeyring: mocks.select, credentialStorageStatus: mocks.status } }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: mocks.open }));
const keyring: CredentialStorageStatus = { backend: "osKeyring", state: "unknown", readVerified: false, writeVerified: false, checkedAt: null, detail: null, vaultExists: false };
const vault: CredentialStorageStatus = { ...keyring, backend: "localVault", state: "locked", vaultExists: true };
const available: CredentialStorageStatus = { ...vault, state: "available", readVerified: true, writeVerified: true };
const setup = (status?: CredentialStorageStatus, request?: DrawerRequest) => {
  const onClose = vi.fn(), onStatus = vi.fn();
  const view = render(<CredentialStorageDrawer status={status} request={request} onClose={onClose} onStatus={onStatus}/>, { wrapper: MemoryRouter });
  return { onClose, onStatus, ...view };
};

describe("credential storage drawer", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: function(this: HTMLDialogElement) { this.open = true; } });
    mocks.verify.mockResolvedValue({ ...keyring, state: "available", readVerified: true, writeVerified: true });
    mocks.create.mockResolvedValue(available); mocks.unlock.mockResolvedValue(available); mocks.lock.mockResolvedValue(vault); mocks.select.mockResolvedValue(keyring); mocks.status.mockResolvedValue(keyring); mocks.open.mockResolvedValue(undefined);
    vi.mocked(window.confirm).mockReturnValue(true);
  });
  it("formats all backend and status labels", () => {
    expect(credentialHelpUrl("Linux x86_64")).toMatch(/#linux$/);
    expect(credentialHelpUrl("MacIntel")).toMatch(/#macos$/);
    expect(credentialHelpUrl("Win32")).toMatch(/#windows$/);
    expect(credentialHelpUrl("unknown")).toMatch(/#os-keyring-troubleshooting$/);
    expect(storageLabel()).toContain("Not checked");
    expect(storageLabel({ ...keyring, state: "available" })).toBe("OS keyring · Available");
    expect(storageLabel(available)).toBe("Local vault · Unlocked");
    expect(storageLabel(vault)).toBe("Local vault · Locked");
    expect(storageLabel({ ...keyring, state: "accessDenied" })).toContain("Access denied or locked");
    expect(storageLabel({ ...keyring, state: "unavailable" })).toContain("Unavailable");
    expect(storageLabel({ ...keyring, state: "error" })).toContain("Unavailable");
  });
  it("shows the primary action for available and inaccessible keyrings", async () => {
    const user = userEvent.setup();
    const { rerender, onStatus, onClose } = setup({ ...keyring, state: "available", checkedAt: "2026-12-26T10:00:00Z" });
    expect(screen.getByText(/Your OS keyring can be accessed/)).toBeInTheDocument();
    await user.click(screen.getByText("Verification details"));
    expect(screen.getByText(/2026-12-26T10:00:00Z/)).toBeVisible();
    await user.click(screen.getByText("Check again"));
    rerender(<CredentialStorageDrawer status={{ ...keyring, state: "accessDenied" }} onStatus={onStatus} onClose={onClose}/>);
    expect(screen.getByText(/Agenthub cannot access your OS keyring/)).toBeInTheDocument();
    await user.click(screen.getByText("Retry access"));
  });
  it("unlocks the vault directly and does not expose reset before expanding recovery", async () => {
    const user = userEvent.setup(); const { onStatus } = setup(vault);
    expect(screen.getByRole("button", { name: "Reset vault", hidden: true })).not.toBeVisible();
    await user.type(screen.getByLabelText("Vault password"), "password");
    await user.click(screen.getByRole("button", { name: "Unlock vault" }));
    expect(mocks.unlock).toHaveBeenCalledWith("password");
    expect(onStatus).toHaveBeenCalledWith(available);
    expect(screen.getByLabelText("Vault password")).toHaveValue("");
  });
  it("handles a help request immediately and offers returning to a provider", async () => {
    const user = userEvent.setup(); const { onClose } = setup(keyring, { mode: "help", returnToProvider: true });
    await waitFor(() => expect(mocks.open).toHaveBeenCalledWith(credentialHelpUrl(navigator.platform)));
    await user.click(screen.getByText("Return to provider")); expect(onClose).toHaveBeenCalled();
  });
  it("opens directly at setup or unlock and returns focus to the provider submit button", async () => {
    const form = document.createElement("form");
    const trigger = document.createElement("button"); trigger.type = "button";
    const save = document.createElement("button"); save.type = "submit";
    form.append(trigger, save); document.body.append(form); trigger.focus();
    const view = setup(keyring, { mode: "create", returnToProvider: true });
    expect(screen.getByText("Create local vault")).toBeInTheDocument();
    view.unmount(); expect(save).toHaveFocus(); form.remove();
    const unlock = setup(available, { mode: "unlock", returnToProvider: false });
    expect(screen.getByText("Unlock local vault")).toBeInTheDocument(); unlock.unmount();
    const unlocked = setup(available, { mode: "overview", returnToProvider: true });
    expect(screen.queryByText("Manage provider keys")).not.toBeInTheDocument(); unlocked.unmount();
  });
  it("falls back to the trigger when opening outside a provider form", () => {
    const trigger = document.createElement("button"); document.body.append(trigger); trigger.focus();
    const view = setup(keyring, { mode: "overview", returnToProvider: true });
    view.unmount(); expect(trigger).toHaveFocus(); trigger.remove();
  });
  it("verifies access, opens help and reports errors", async () => {
    const user = userEvent.setup(); const { onStatus } = setup({ ...keyring, detail: "Needs attention" });
    expect(screen.getByText("Needs attention")).toBeInTheDocument();
    await user.click(screen.getByText("Check keyring")); expect(mocks.verify).toHaveBeenCalled(); expect(onStatus).toHaveBeenCalled();
    await user.click(screen.getByText("Unlock help")); expect(mocks.open).toHaveBeenCalledWith(expect.stringContaining("credential-storage"));
    mocks.open.mockRejectedValueOnce(new Error("offline")); await user.click(screen.getByText("Unlock help")); expect(await screen.findByRole("alert")).toHaveTextContent("Could not open documentation");
    mocks.verify.mockRejectedValueOnce(new Error("locked")); await user.click(screen.getByText("Check keyring")); expect(await screen.findByRole("alert")).toHaveTextContent("locked");
    mocks.verify.mockRejectedValueOnce(new Error("failed")); mocks.status.mockRejectedValueOnce(new Error("failed")); await user.click(screen.getByText("Check keyring")); expect(await screen.findByRole("alert")).toHaveTextContent("failed");
  });
  it("opens documentation in demo mode and shows verified access", async () => {
    vi.stubEnv("VITE_DEMO_MODE", "true");
    const open = vi.spyOn(window, "open").mockImplementation(() => null);
    try {
      const user = userEvent.setup(); setup({ ...keyring, readVerified: true, writeVerified: true });
      expect(screen.getByText(/Read access: verified/)).toBeInTheDocument();
      await user.click(screen.getByText("Unlock help")); expect(open).toHaveBeenCalled();
    } finally { open.mockRestore(); vi.unstubAllEnvs(); }
  });
  it("prevents closing while a storage operation is running and offers reset from keyring", async () => {
    let finish!: (value: CredentialStorageStatus) => void;
    mocks.verify.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
    const user = userEvent.setup(); const { onClose } = setup({ ...keyring, vaultExists: true });
    await user.click(screen.getByText("Check keyring"));
    fireEvent(screen.getByRole("dialog"), new Event("cancel", { bubbles: true, cancelable: true })); expect(onClose).not.toHaveBeenCalled();
    finish(keyring); await waitFor(() => expect(screen.getByText("Check keyring")).toBeEnabled());
    await user.click(screen.getByText("Recovery options"));
    await user.click(screen.getByText("Reset vault")); expect(screen.getByText("Reset local vault")).toBeInTheDocument();
  });
  it("rejects a missing password input", async () => {
    const user = userEvent.setup(); setup(keyring);
    await user.click(screen.getByText("Use a password-protected vault"));
    const input = screen.getByLabelText("Vault password"); const form = input.closest("form")!;
    input.remove(); fireEvent.submit(form);
    expect(screen.getByRole("alert")).toHaveTextContent("password is required");
  });
  it("creates a vault after matching passwords and can go back", async () => {
    const user = userEvent.setup(); const { onStatus } = setup(keyring);
    await user.click(screen.getByText("Use a password-protected vault"));
    fireEvent.submit(screen.getByRole("button", { name: "Create and use vault" }).closest("form")!);
    expect(screen.getByRole("alert")).toHaveTextContent("password is required");
    await user.type(screen.getByLabelText("Vault password"), "first"); await user.type(screen.getByLabelText("Confirm password"), "second");
    await user.click(screen.getByText("Create and use vault")); expect(screen.getByRole("alert")).toHaveTextContent("Passwords do not match");
    await user.click(screen.getByText("Back")); await user.click(screen.getByText("Use a password-protected vault"));
    await user.type(screen.getByLabelText("Vault password"), "password"); await user.type(screen.getByLabelText("Confirm password"), "password");
    await user.click(screen.getByText("Create and use vault")); await waitFor(() => expect(mocks.create).toHaveBeenCalledWith("password", false)); expect(onStatus).toHaveBeenCalledWith(available);
  });
  it("unlocks an existing vault and handles cancel", async () => {
    const user = userEvent.setup(); const { onClose } = setup({ ...keyring, vaultExists: true });
    await user.click(screen.getByText("Unlock existing vault")); await user.type(screen.getByLabelText("Vault password"), "password"); await user.click(screen.getByText("Unlock and use vault")); await waitFor(() => expect(mocks.unlock).toHaveBeenCalledWith("password"));
    fireEvent(screen.getByRole("dialog"), new Event("cancel", { bubbles: true, cancelable: true })); expect(onClose).toHaveBeenCalled();
  });
  it("locks, switches back and resets only after confirmation", async () => {
    const user = userEvent.setup(); const { rerender, onStatus, onClose } = setup(available);
    await user.click(screen.getByText("Lock vault")); await waitFor(() => expect(mocks.lock).toHaveBeenCalled());
    vi.mocked(window.confirm).mockReturnValueOnce(false); await user.click(screen.getByText("Switch to OS keyring")); expect(mocks.select).not.toHaveBeenCalled();
    await user.click(screen.getByText("Switch to OS keyring")); await waitFor(() => expect(mocks.select).toHaveBeenCalled());
    rerender(<CredentialStorageDrawer status={vault} onClose={onClose} onStatus={onStatus}/>);
    expect(screen.getByLabelText("Vault password")).toBeInTheDocument();
    await user.click(screen.getByText("Recovery options"));
    await user.click(screen.getByText("Reset vault")); await user.type(screen.getByLabelText("Vault password"), "new"); await user.type(screen.getByLabelText("Confirm password"), "new");
    vi.mocked(window.confirm).mockReturnValueOnce(false); await user.click(screen.getByText("Reset vault", { selector: "button[type=submit]" })); expect(mocks.create).not.toHaveBeenCalled();
    await user.type(screen.getByLabelText("Vault password"), "new"); await user.type(screen.getByLabelText("Confirm password"), "new");
    await user.click(screen.getByText("Reset vault", { selector: "button[type=submit]" })); await waitFor(() => expect(mocks.create).toHaveBeenCalledWith("new", true));
  });
  it("shows unknown status and closes with the close button", async () => {
    const user = userEvent.setup(); const { onClose } = setup(); expect(screen.getByText(/Status is not available/)).toBeInTheDocument(); await user.click(screen.getByLabelText("Close credential storage")); expect(onClose).toHaveBeenCalled();
  });
});
