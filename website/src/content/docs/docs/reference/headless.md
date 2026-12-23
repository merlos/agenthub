---
title: Headless mode
description: Run an existing Agenthub configuration without the desktop interface.
---

Configure at least one provider and enable an application in the desktop app first. Quit the desktop app, then run as the same operating-system user:

```sh
agenthub --headless
```

Agenthub starts the enabled loopback endpoints and runs in the foreground. An empty setup or a listener startup failure causes a nonzero exit; no partial set of endpoints is left running. There is no headless setup or management CLI. Stop the process before using the desktop app to make changes, and restart it to apply settings.

Only one current-version desktop or headless process can use the data directory at a time. Quit older versions as well: they do not participate in the instance lock. Ctrl+C and Unix SIGTERM initiate shutdown; active requests have up to 10 seconds to finish. A service manager can run the foreground command, but must provide the same user, home and configuration environment, and access to that user's unlocked OS keyring. Keyring availability depends on the platform and session; a service may not be able to unlock it automatically. Provider secrets are not accepted as command-line options or stored in configuration files.

The command does not initialize the desktop or require a display, but the normal installed package may still require desktop libraries. It does not expose endpoints beyond loopback.

## Terminal events

For each request, Agenthub prints a start and a completion event with a matching ID. Completion includes the application, provider and model when known, HTTP status, safe error category, input and output tokens when reported, elapsed time and output tokens per elapsed second. The rate includes network and waiting time, not just model generation. Streaming requests finish when the stream ends; interrupted streams are marked. Missing token usage is displayed as `—`.

Times use the local timezone and include its UTC offset. Credentials, headers, prompts, responses, arbitrary paths and query strings are not printed. The output still contains operational metadata, so protect any redirected logs. Terminal events are separate from SQLite statistics and opt-in conversation logs. Supported interactive terminals use color; setting `NO_COLOR` or `TERM=dumb`, or redirecting output, disables it.
