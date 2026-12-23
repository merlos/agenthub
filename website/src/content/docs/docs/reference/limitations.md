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
- Aggregate model discovery fails if any required catalog is unavailable; partial model lists and automatic fallback are not supported.
- Configuration file changes require an application restart.
- Headless mode runs an existing desktop configuration; it does not provide setup or management commands. OS keyring access is still required for providers with credentials.

Capability errors are returned explicitly rather than sending a known-invalid upstream request.
