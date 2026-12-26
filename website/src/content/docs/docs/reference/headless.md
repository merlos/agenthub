---
title: Headless mode
description: Keep your application connections running without opening the desktop app.
---

Headless mode runs Agenthub without opening its desktop window. Your applications can keep using their existing connections while Agenthub runs in a terminal or under a service manager.

You still use the desktop app to set up providers and applications. Headless mode runs that setup; it does not provide commands for creating or managing it.

## Get started

1. Open the Agenthub desktop app.
2. Add a provider and create at least one application connection. Make sure the connection is enabled.
3. Quit the desktop app.
4. Open a terminal as the same user and run:

```sh
agenthub --headless
```

Agenthub prints the connections it has started and keeps running in that terminal. Leave it open while your applications are using Agenthub.

### Stop or change your setup

Press **Ctrl+C** to stop Agenthub. It gives active requests up to 10 seconds to finish before closing. On Unix, a service manager can also stop it with `SIGTERM`.

To change providers or applications, stop headless mode, open the desktop app, make your changes, and quit it before starting headless mode again. Configuration-file changes also require a restart.

## Use a different configuration

If you have an existing TOML configuration file, select it with `--config`:

```sh
agenthub --headless --config /path/to/work.toml
```

The file must exist and contain valid settings. Agenthub does not fall back to the default configuration if it cannot load the selected file.

Selecting a config file alone does **not** create a separate profile. To keep different providers, applications, and statistics, set `storage.data_directory` in that file. See [Configuration](../configuration/) for details.

Set up a new profile in the desktop first, using the same file:

```sh
agenthub --config /path/to/work.toml
```

Then quit the desktop app and run the headless command above.

Only one Agenthub process can use a particular data folder at a time. Separate profiles can run together, but their application ports must not overlap. Changing the automatic port range does not change ports already assigned to applications.

## If Agenthub will not start

| Message or problem | What to do |
| --- | --- |
| No enabled applications | Open the desktop app with the same configuration and enable an application connection. |
| Another instance may be running | Quit the desktop app or other headless process using this data folder. Quit older Agenthub versions too; they do not use the current instance lock. |
| Could not start an endpoint | Check whether another application or profile is already using that port. Change the connection's port in the desktop app if needed. |
| Configuration could not be loaded | Check the selected file's path, permissions, and TOML settings. |
| Provider credentials are unavailable | Run as the user who configured the provider and make sure that user's OS keyring is unlocked and accessible. |

If any enabled connection cannot start, Agenthub stops the connections it already started and exits with an error. It does not leave a partly running setup.

## Understand the terminal output

For each request, Agenthub prints a start event and a completion event with the same request ID. The completion shows:

- The application, provider, and model, when known.
- The HTTP status and a brief error category if something went wrong.
- Input and output token counts, when the provider reports them.
- Elapsed time and output tokens per second.

The speed includes network delays and waiting time, not just the time spent generating tokens. A streaming request completes when its stream ends; interrupted streams are marked. A `—` means the provider did not report that token count.

Timestamps use your local timezone and include the UTC offset. Interactive terminals use color where supported. Set `NO_COLOR` or `TERM=dumb` to disable it; redirected output is also uncolored.

### What is logged?

Terminal events do not print credentials, headers, prompts, responses, arbitrary paths, or query strings. They still contain operational details such as application and model names, so protect any saved terminal output.

This output is separate from the statistics stored in SQLite and from optional conversation logs. Conversation logs can contain prompts and responses and must be explicitly enabled. See [Privacy and storage](../privacy-and-storage/).

## Run under a service manager

Headless mode stays in the foreground, so a service manager can start it, keep it running, and stop it. Use an absolute configuration path and run the service as the user who set up Agenthub.

The service needs the correct home and configuration environment, plus access to that user's unlocked OS keyring. Headless mode cannot unlock the local vault and exits if the profile selects it; switch to the OS keyring in the desktop app first. Keyring access depends on the operating system and login session; a background service may not be able to unlock it automatically. Do not put provider API keys in service arguments or TOML files.

## What headless mode does not do

- **No remote access:** connections remain local to this computer. Only `127.0.0.1` and `::1` are accepted as bind addresses.
- **No web-based administration:** there is no network endpoint for reading or editing configuration. Use the desktop app or edit the file directly.
- **No display required:** headless mode does not open the desktop, but the installed package may still depend on desktop libraries.
