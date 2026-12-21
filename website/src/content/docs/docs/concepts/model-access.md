---
title: Model access
description: Control which models each application can list and call.
---

Each selected provider in an application connection uses one of three policies. A connection following the global default applies one policy to its effective provider.

## Default model only

Only the effective provider’s configured default model is listed and permitted. This is the default for new connections.

## Selected models

Load the provider catalog and choose exact upstream model IDs. Search models, select all visible models, clear selections, or copy the public model ID. An empty selection blocks every model request and requires an explicit **Intentionally block all models** choice in the form. Selections are retained while toggling providers before saving.

## All provider models

Agenthub discovers the provider’s complete model list, using a shared in-memory cache lasting up to five minutes. New models become available after expiry or manual **Refresh models**. Saving or deleting a provider invalidates its cache. Failures are not cached, and failed refreshes discard the old catalog.

Discovery failures return `502 model_discovery_failed` with the provider name; Agenthub does not silently broaden access or return a partial aggregated catalog. Inference requests discover only their routed provider, so another provider's discovery failure does not block them.

**Check connection** and model loading indicate catalog availability, not guaranteed model access, streaming support, or endpoint support.

Every inference endpoint rejects disallowed models with `403 model_not_allowed` before forwarding. Multipart requests must include exactly one nonempty `model` field.

`GET /v1/models` aggregates enabled models. Multiple providers use the provider prefix on every public ID; single-provider connections retain unprefixed IDs. Agenthub removes its prefix before forwarding JSON or multipart requests, preserving upstream model IDs and uploaded file contents.
