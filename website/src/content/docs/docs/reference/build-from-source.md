---
title: Build from source
description: Run Agenthub from its source code or create a platform bundle.
---

Use the [install page](/agenthub/download/) unless you specifically need to
develop Agenthub, inspect a local build, or create your own package.

## Requirements

- A supported Node.js release: 22.12+, 24, or 26+
- Rust stable
- Git
- The [Tauri 2 system dependencies](https://v2.tauri.app/start/prerequisites/) for your operating system

## Build and run

```bash
git clone https://github.com/merlos/agenthub.git
cd agenthub
npm install
npm run tauri dev
```

This starts the React frontend through Vite and opens it in the native Tauri window.

To create an optimized application bundle:

```bash
npm run tauri build
```

Tauri writes platform-specific artifacts under `src-tauri/target/release/bundle/`.

## Arch Linux source package

On Arch Linux with `makepkg` installed, run from the repository root:

```bash
npm run package:source
npm run package:aur
```

The local output is `artifacts/aur/agenthub-<version>-1.src.tar.gz`. It contains
the PKGBUILD, `.SRCINFO`, and application sources. The source archive is created
from committed `HEAD`, so commit packaging changes before generating it.

Extract the package, enter its `agenthub/` directory, and run `makepkg -si`.
Downloading npm and Cargo dependencies still requires network access.

## Verify the source tree

```bash
npm test
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
```

:::note
The browser-only demo (`npm run demo`) contains fake, in-memory data for screenshots. It does not start proxy listeners or access your provider credentials.
:::
