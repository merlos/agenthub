---
title: Credential storage
description: Get working again when credential storage is locked or unavailable.
---

## Get working again

Agenthub uses your operating system's keyring by default. If it cannot save or read a provider key:

1. Open **Credential storage** in the sidebar, or select **Retry access** in the provider form.
2. Follow the instructions for [Linux](#linux), [macOS](#macos), or [Windows](#windows) below.
3. Return to the panel and select **Retry access**. If you have not checked before, the button is **Check keyring**; after successful access it is **Check again**.
4. Return to your provider form and explicitly select **Save provider**. Opening the panel does not discard your entered provider details or API key.

If you cannot or do not want to make the OS keyring accessible, [use a password-protected vault](#use-a-password-protected-vault). You do not need to unlock the OS keyring first.

### What the status means

The sidebar shows the selected storage and its **last known** status, not a continuous guarantee.

| Status | Meaning | Next action |
| --- | --- | --- |
| OS keyring · Not checked | Access has not been confirmed. This is normal on a fresh launch. | Add a provider, or select **Check keyring** when needed. |
| OS keyring · Available | A credential operation succeeded. Read and write verification may differ. | Save your provider; expand **Verification details** for more information. |
| OS keyring · Access denied or locked | The OS could not grant access; it did not necessarily identify the cause. | Follow your platform's instructions, then select **Retry access**. |
| OS keyring · Unavailable | The credential service failed or could not be reached. | Check the platform instructions, or use the local vault. |
| Local vault · Locked | The vault has not been unlocked in this Agenthub session. | Enter the vault password in the panel and select **Unlock vault**. |
| Local vault · Unlocked | Agenthub can access keys in this vault. | Return to your provider form or select **Manage provider keys**. |

Checking the keyring creates, reads, and removes a temporary test entry. It does not modify provider keys, but your OS may display an unlock or permission prompt. Agenthub does not perform this write test automatically on launch. You can view statistics without unlocking storage.

## OS keyring troubleshooting

Use the credential manager belonging to the **same OS user** who runs Agenthub. Do not delete a login keyring, disable its password, or broadly grant access just to resolve an error: it may hold credentials used by other applications.

## Linux

### GNOME Keyring / Passwords and Keys

1. Open **Passwords and Keys** (also called **Seahorse**) from your app launcher.
2. Under **Passwords**, select the keyring Agenthub uses, usually your default **Login** keyring.
3. Right-click it and select **Unlock**, or select the closed-lock icon beside it.
4. Enter that keyring's password. It is often your login password, but may differ.
5. Return to Agenthub and select **Retry access**.

See GNOME's [Unlock your keyrings](https://help.gnome.org/users/seahorse/stable/keyring-unlock.html.en) instructions. If Passwords and Keys or a login keyring is missing, follow your distribution's GNOME Keyring setup documentation rather than creating a passwordless keyring.

### KDE Plasma / KWallet

1. Open **KWallet Manager** from your app launcher.
2. Open the wallet used by your desktop and enter its password when prompted.
3. Review any access prompt and allow Agenthub only if you trust the installed application.
4. Return to Agenthub and select **Retry access**.

Agenthub's Linux backend uses **Secret Service**. An open KWallet alone is not sufficient if your installed KWallet version or configuration does not expose that interface. Consult the [KWallet Handbook](https://docs.kde.org/stable_kf6/en/kwalletmanager/kwalletmanager/index.html) and your distribution's documentation for Secret Service support; names and settings vary by version.

### Other desktops and window managers

1. Check your distribution's instructions for running a Secret Service implementation, such as GNOME Keyring or a compatible KWallet installation.
2. Ensure it runs in your normal desktop user session, with the session D-Bus available.
3. Use that service's credential manager to unlock it, then retry in Agenthub.

If you do not have such a service, the local vault is an alternative. Avoid launching a second, conflicting credential service or copying API keys into startup scripts. Services launched outside your desktop session may not have the same keyring access; see [Headless mode](../../reference/headless/).

## macOS

1. Search for **Keychain Access** in Spotlight and open it.
2. Select the **login** keychain. If it is locked, use its unlock action and enter the keychain password.
3. Return to Agenthub and select **Retry access**.
4. If macOS asks for keychain access, verify that the requesting application is your trusted Agenthub installation before approving.

The keychain password can differ from your current account password. See Apple's guidance on [keychain password prompts](https://support.apple.com/guide/keychain-access/kyca1242/mac) and [reauthorizing a trusted app](https://support.apple.com/guide/keychain-access/kyca1331/mac). Do not reset the login keychain merely to fix Agenthub access; that can affect other saved credentials.

## Windows

Windows Credential Manager does not have the same “unlock login keyring” workflow as GNOME Keyring or macOS.

1. Run Agenthub as your normal signed-in Windows user, not as a different account.
2. Search the taskbar for **Credential Manager** and open **Credential Manager Control panel**.
3. Select **Windows Credentials** to check whether your user can access credential management. Do not manually delete Agenthub or other application entries.
4. Return to Agenthub and select **Retry access**.
5. If access is still denied on a managed computer, ask your administrator whether credential storage is restricted. Alternatively, use the password-protected vault if your organization's policy permits it.

See Microsoft's [Credential Manager in Windows](https://support.microsoft.com/en-us/windows/accessing-credential-manager-1b5c916a-6a16-889f-8581-fc16e8165ac0) instructions. Agenthub cannot bypass account or organizational access restrictions.

## Use a password-protected vault

1. Open **Credential storage** and select **Use a password-protected vault**. You can also choose it directly from a provider form's recovery actions.
2. Read the storage and recovery notice. Enter a strong passphrase and **Confirm password**.
3. Select **Create and use vault**. Agenthub creates an encrypted vault and explicitly selects it.
4. If you were editing a provider, select **Return to provider**, then **Save provider**. Otherwise, select **Manage provider keys** and add keys on **Providers**.
5. When you restart Agenthub, open the panel, enter your password, and select **Unlock vault**.

If a vault already exists, use **Unlock existing vault** instead of creating another one. Keys are not automatically copied from the OS keyring. Reuse your existing provider tokens if you have them elsewhere, or obtain replacement tokens from the providers. If replacing tokens, consider revoking the old ones.

Existing OS-keyring entries, provider settings, and application connections remain unchanged. Agenthub never automatically switches or merges credential stores. Under **Storage options**, you can explicitly **Switch to OS keyring** later; the vault is preserved.

## Forgotten password or damaged vault

**You cannot recover a forgotten vault password, but you can obtain replacement API keys from your providers.** A backup encrypted with the same forgotten password will not solve that problem.

1. Open the panel and expand **Recovery options**.
2. Select **Reset vault**.
3. Choose and confirm a new password, then select **Reset vault** and confirm the permanent loss of existing vault keys.
4. Open **Providers** and add replacement API keys. Revoke old provider tokens where appropriate.

Reset does **not** delete provider settings, application connections, statistics, or OS-keyring entries. It cannot revoke tokens at a provider.

If you know the password but the file may be damaged, **do not reset immediately**. Agenthub cannot reliably distinguish incorrect passwords from damaged ciphertext. Stop Agenthub, preserve the damaged file, and restore a known-good backup of the vault and its original profile identity before trying again. A backup may contain older tokens; verify them at the provider. See [Privacy and storage](../../reference/privacy-and-storage/) for profile backup requirements.

## Advanced details

### Security and backups

The vault is stored as `credentials.vault` in the profile's data folder. It uses Argon2id (64 MiB, three iterations, one lane) and XChaCha20-Poly1305 authenticated encryption with fresh random nonces. The encrypted data is bound to the profile identity. Back up the vault and `.profile-id` together; a backup remains inaccessible without the password. `credential-backend` records the selected backend, not secrets.

The password and unlocked keys are held in application memory, not saved to disk by Agenthub. Password protection helps protect a copied vault at rest; it does not protect an unlocked session against malware running as your user, memory inspection, or operating-system swap. Protect your account and backups. On Unix, Agenthub creates vault files with owner-only permissions. On Windows, vault files inherit the data folder's access controls; ensure that folder is restricted to your account.

Headless mode cannot unlock a local vault. To use headless mode, explicitly switch to the OS keyring in the desktop app and ensure the headless process can access it.

### Requests while locked

Requests that need credentials cannot proceed while storage is inaccessible. Already-dispatched requests may finish after you select **Lock vault**.

New Ollama or compatible providers created without a key are explicitly marked anonymous and continue working while storage is locked. Older optional-auth providers whose credential state is unknown fail conservatively rather than silently dropping a potentially required key.

### Documentation availability

**Unlock help** opens this public website in your browser, normally at the section for your OS. It requires access to the website; documentation is not bundled inside the app. If the page cannot open, use the URL shown in the panel.
