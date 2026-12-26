---
title: Security model
description: How Agenthub protects local endpoints and provider credentials.
---

## Local listeners

Application endpoints bind only to loopback addresses. Remote exposure is outside Agenthub’s supported scope. Each application receives its own generated 320-bit bearer key.

## Provider credentials

Provider secrets are stored in the operating system keyring by default, or in an explicitly selected password-protected local vault. They are never stored in plaintext in SQLite, TOML configuration, or conversation logs, and saved provider keys are not returned to the frontend. The vault is locked after restart and its password cannot be recovered. See [Credential storage](../../guides/credential-storage/) for the security tradeoffs.

## Stored data

SQLite contains provider metadata, application configuration, and request statistics—but never request or response bodies. Optional conversation logs are separate rotated JSONL files and are disabled by default.

:::danger
Conversation logs can contain sensitive prompts and responses. Enable them only when you understand and accept that risk.
:::
