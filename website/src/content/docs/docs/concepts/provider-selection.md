---
title: Provider selection
description: Defaults, multiple providers, and model prefixes.
---

The first configured provider becomes the default. A connection can follow that default or explicitly select one or more providers.

- **Default provider:** the application follows future changes to the global default.
- **Pinned provider:** requests continue to use that exact provider until the connection is edited.
- **Multiple providers:** use **Add another provider** in the connection form and check the providers to expose. Configure each provider's model policy independently.

## Model prefixes

Every provider has a unique prefix, configured on the **Providers** page. Defaults include `oai` for OpenAI, `ant` for Anthropic, `az` for Azure, `gem` for Gemini, `aws` for Bedrock, `or` for OpenRouter, `ds` for DeepSeek, and `ollama` for Ollama. Compatible endpoints use a display-name slug. Duplicate defaults get numbered suffixes.

For multiple providers, clients must send `prefix/model`, for example:

```text
az/gpt-4o
oai/gpt-4o
or/openai/gpt-4o
```

The first slash separates Agenthub's prefix from the exact upstream model/deployment ID. Identical models on different providers remain distinct. Missing or unprefixed multi-provider models return `400 model_prefix_required`; unselected prefixes return `403 provider_not_allowed`.

Single-provider connections list unprefixed IDs and accept both unprefixed IDs and their own prefixed IDs. Adding a second provider therefore requires updating existing client model names. Prefix edits affect all connections using that provider and require confirmation.

## Deleting providers

Deleting the default promotes the next available provider. Only applications following the global default follow that change. Explicit connections never silently fall back: remove or replace the unavailable provider in the connection form. Other selected providers remain callable by prefix, but `/v1/models` fails until the unavailable reference is resolved.

Model policy still applies after provider changes. Selected-model policies retain their saved exact IDs; all-model policies discover the newly effective provider’s catalog.
