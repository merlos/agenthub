---
title: Limitations
description: Current capability boundaries and expected behavior.
---

- Agenthub supports local loopback access only. Remote exposure is out of scope.
- Anthropic and Gemini translation is limited to non-streaming OpenAI chat requests.
- Other supported providers rely on their OpenAI-compatible APIs.
- Image, audio, and embedding support depends on the upstream provider and selected model.
- A provider listing a model does not guarantee endpoint support or account access.
- Providers that omit usage still appear in statistics with zero token counts.
- Metadata removed by retention cannot be reconstructed; retained totals are not necessarily lifetime totals.
- Providers without a working model-list endpoint cannot use **All provider models** and should use default-only or selected-model policy.
- Multi-provider connections require prefixed model IDs. Adding a second provider or editing a provider prefix requires updating client model names.
- Catalog checks do not guarantee inference access or endpoint capabilities. Cached catalogs may be up to five minutes old; manual refresh bypasses the cache.
- Automatic and manual provider checks test only a short non-streaming chat request to the saved default model; they may consume quota or incur charges and do not verify client configuration, application policies, other models, or streaming. Some models may reject the test parameters or return an unverifiable response even when other requests work.
- Aggregate model discovery fails if any required catalog is unavailable; partial model lists and automatic fallback are not supported.
- Configuration file changes require an application restart.
- Headless mode runs an existing desktop configuration; it does not provide setup or management commands. It cannot unlock the local vault; select OS-keyring storage and make it accessible to the headless process.

Capability errors are returned explicitly rather than sending a known-invalid upstream request.
