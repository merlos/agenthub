# Agenthub functionality

Agenthub is a local Tauri gateway. Each registered application receives an
isolated loopback port and bearer token and uses Agenthub as an
OpenAI-compatible API. Agenthub selects a configured provider, adapts the
request where necessary, and records operational metadata.

For marketing capture, the development-only browser demo supplies fake,
in-memory data without accessing Tauri, persistent storage, secrets, providers,
or local proxy listeners. See the development section in `README.md`.

Getting-started documentation includes automatically recorded, silent browser
walkthroughs for provider setup, application creation, and client configuration,
alongside the existing demo screenshots. The first-provider capture uses the
demo-only `?demoScenario=onboarding` flag to start with empty providers,
applications, and traffic; saving its first provider makes it default. Normal
demo routes retain populated fixtures. Recordings use fake credentials and
simulated model discovery; the client configuration preview uses fake data and does
not demonstrate a running proxy or real provider request. Videos have playback
controls, poster images, and written instructions, without autoplay.
Recording-only cursor movement, target highlights, pre-action pauses, and click
pulses identify buttons and fields before interaction. These effects do not
alter the application UI or regular screenshot captures.

## Version

The installed application version appears at the bottom of the sidebar. Run
`agenthub --version` to print the version without starting the desktop app.

## Configuration selection and folder-based profiles

`agenthub --config /path/to/config.toml` launches the desktop with an existing
TOML file; `agenthub --headless --config /path/to/config.toml` uses the same file
without the desktop. The flags can appear in either order. Relative config paths
resolve against the launch working directory. An explicitly selected file must
exist and be readable and valid; there is no fallback or merge with the default.
Without the flag, Agenthub continues to create/load the platform-default file.
Help/version are standalone options. Invalid arguments exit with status 2;
headless startup errors exit with status 1.

The optional, file-only setting `[storage] data_directory = "/path/to/data"`
selects the exact data folder, without appending a profile name or `profiles/`
subfolder. Relative data paths resolve against the selected config file's
directory; an empty value is invalid. Paths are literal: `~` and environment
variables are not expanded. Without this setting, storage remains `~/.agenthub`.
The data folder is the profile: it contains a separate `agenthub.db`, default
conversation and provider-check logs, `agenthub.lock`, and a persistent
`.profile-id`. Missing folders are created with private directory permissions
where supported. Prefer local filesystems over network shares or cloud-synced
folders. New profiles start empty; configure providers and applications in the
desktop before running them headless.

Custom folders get a generated UUID identity and a corresponding OS-keyring
namespace. Existing default storage retains the `agenthub` credential namespace.
The identity moves with the whole folder; changing the configured path alone
does not move data or credentials. A copied folder retains the original identity
and therefore shares its credential namespace; copying is not an independent
clone. Use a new empty folder and configure credentials for an independent profile.
Do not delete or regenerate `.profile-id`; a custom folder with a database but
no identity is rejected. A symlinked or malformed identity is rejected as well.
An existing default folder may acquire its backward-compatible identity on upgrade.

Two configs selecting the same folder share the profile and instance lock,
including through directory symlinks. Different folders can run simultaneously,
but listener ports and custom conversation-log directories must not overlap.
Port ranges only affect new allocations, not already stored application ports.
Profiles are not an OS-user security boundary. Legacy database/log migration is
limited to the original default data location, never a new custom folder.
Older versions may ignore `[storage]`; profile configs require a supporting version.

Settings shows the active profile identity, config path, active data folder, and
a pending destination if the file's storage setting is edited manually. Storage
selection is not editable in the UI and never switches the live database.
Settings saves still target the selected config and preserve storage settings.
Restart with the same `--config` option to apply changes; no hot reload is provided.

## Headless operation

`agenthub --headless` runs the existing gateway configuration in the foreground
without starting the desktop or requiring a display. First configure and enable
at least one application in the desktop app, then quit it and run the command
as the same OS user. A headless session or service must have access to that user's
unlocked OS keyring. Headless mode cannot unlock a local vault and exits if one is
selected. No CLI for setup or management is provided. Changes require restarting the process.

Only one current-version desktop or headless instance can hold the data-directory
instance lock. Different data folders allow simultaneous profiles, provided their
actual listener ports do not overlap. Quit older versions too; they do not participate in this lock.
Headless startup exits nonzero if there are no enabled applications or any enabled
listener fails to start; already-started listeners are closed. Enabled endpoints
are listed without keys. Ctrl+C and Unix SIGTERM initiate graceful shutdown, with
up to 10 seconds for in-flight requests before they are interrupted. The normal
packaged binary may still require installed desktop libraries even without a display.

Headless stdout reports request start and completion with a request ID, local time
and UTC offset, application, method and recognized endpoint, provider/model when
known, HTTP status, safe error category, token counts, elapsed time and output
tokens per elapsed second. Streaming completions are reported after the stream
ends; disconnections and stream errors are identified. Unknown usage is `—`;
throughput includes waiting and network time. The terminal events omit credentials,
headers, request and response bodies, arbitrary paths and query strings. Terminal
control characters are stripped from displayed names. ANSI colors are used only
on interactive terminals except when `NO_COLOR` is set or `TERM=dumb`. Redirected
output is plain text and may still contain sensitive operational metadata. Terminal
output is separate from the opt-in conversation logs and SQLite statistics.

## Packaging

Agenthub is licensed under `GPL-3.0-or-later`. The root `LICENSE` contains the
full license text. Tauri bundles include it as a resource and declare it as
the installer license; the Arch package installs it under
`/usr/share/licenses/agenthub/LICENSE`. Committed source archives include it.

Source development and frontend tests require a supported Node.js release
(22.12+, 24, or 26+). The combined frontend test suite requires both root and
website dependencies, including Astro's shared TypeScript configuration.
Website builds also require both dependency sets: Astro type-checks colocated
test files that import the root Vitest dependency.

The homepage has one Install entry point, which opens the download page. The
documentation starts with product orientation and setup rather than duplicating
installation instructions. Its introduction uses the standard documentation
layout with the side navigation, explains Agenthub in nontechnical terms, and
presents three ordered visual setup cards (first provider, connect an application,
and client configuration), followed by Concepts and Reference links. The former
installation documentation URL remains as a short pointer for existing links;
source compilation has its own reference page.

The download page fetches
the latest published, non-prerelease GitHub Release at page load, displays its
version and publication date (UTC), and links directly to attached packages and
available SHA-256 checksums. A detected Windows, macOS, or Linux platform is
shown first while other operating systems are available through an accessible
disclosure; unsupported and mobile devices see every choice immediately. Linux
distribution and CPU architecture are not inferred. The page includes Windows,
macOS, Debian/Ubuntu, and Arch installation steps and ends with a prominent link
to first-provider setup. Download selection highlights that next step. Missing
packages are marked unavailable; failed release lookups and browsers without
JavaScript have a GitHub Releases fallback. Older releases are linked on GitHub.

Arch x86_64 users may install the prebuilt package through the signed CAUR
repository at `https://www.merlos.org/caur-repo/`. The install page provides its
curl setup command, tells users to review the script and independently verify
the signing fingerprint before running it, and retains the GitHub source package
and source-build documentation as alternatives.

Publishing a manually created GitHub Release for a matching `vX.Y.Z` tag
triggers GitHub Actions to build Windows MSI,
macOS DMG, and Debian DEB installers for x64 and ARM64, plus an Arch source package,
and attach them to that existing release after all checks succeed. The workflow
does not create releases or change their metadata; a manual trigger supports
existing releases and retries. Platform signing and
GPG-signed checksums are opt-in; see `HOW-TO-RELEASE.md` for credentials,
release instructions, and limitations. Each package and the standalone source
archive has its own `.sha256` file.
Opt-in macOS releases use Developer ID Application signing and App Store Connect
team API credentials for notarization, not Apple ID/app-specific passwords.
The Arch release asset is `agenthub-X.Y.Z-1-arch.src.tar.gz`; its PKGBUILD
downloads the separately published `agenthub-X.Y.Z-source.tar.gz` archive.

Arch packaging builds a self-contained source package locally with `makepkg`.
It includes the PKGBUILD, `.SRCINFO`, and the application source archive; it
does not compile a binary or publish to AUR. Building the application from this
package still requires network access for npm and Cargo dependencies.
The Arch recipe disables makepkg's GCC LTO locally because its native objects
are incompatible with Rust's lld linker; Cargo's Rust LTO settings are unchanged.
It enables Tauri's production custom protocol so the installed binary serves the
bundled frontend rather than trying to connect to the Vite development server.

## Applications

- Create, edit, enable, disable, and delete application endpoints.
- Allocate one port and cryptographically random 320-bit key per application.
- Regenerate keys when client credentials need to be revoked.
- Select one or more providers for an application, or follow the current global
  default in single-provider mode. Each selected provider has its own model policy.
- Multi-provider connections route requests by `prefix/model` (for example,
  `az/gpt-4o` and `ant/claude-sonnet-4-5`), including identical model IDs on
  different providers. Single-provider connections continue to list unprefixed
  IDs and accept both unprefixed and their own prefixed IDs.
- The connection form supports provider/model search, per-provider model
  selection, explicit block-all access, catalog checks, and manual refresh.
  Checks indicate catalog availability, not guaranteed inference capability.
- Configure client previews include the application's endpoint, generated key,
  and a model ID. Treat copied configurations as credentials.
- Adding a second provider warns about required client model-name changes.
  Removing providers and changing prefixes show impact warnings.
- View retained token usage for each application, including daily and monthly
  charts and a breakdown of every provider used by that application.
- Bind listeners only to `127.0.0.1` or `::1`.
- Provider requests allow up to 30 minutes by default; `server.request_timeout_seconds`
  in `config.toml` can override this for slower or faster environments.

## Providers

- Native configuration presets for OpenAI, Azure OpenAI, Anthropic, Google
  Gemini, and Amazon Bedrock.
- Presets for OpenRouter, DeepSeek (`deepseek-flash` for new providers), and local
  Ollama (`http://localhost:11434/v1`). Existing provider models are not changed.
- Generic OpenAI-compatible endpoint support, including loopback services.
- Provider credentials are write-only in the UI and stored in the OS keyring by default. The sidebar reports credential storage status and opens a diagnostic drawer. Users may explicitly select a password-protected local vault instead; there is no automatic fallback or token migration. The vault starts locked after restart. Resetting a forgotten password deletes vault tokens but preserves provider and application settings. Tokens may be re-entered or replaced at their providers. The vault uses Argon2id (64 MiB, three iterations, one lane) and XChaCha20-Poly1305; protect the password and back up the vault with the profile identity. At-rest encryption does not protect an unlocked session against malware or memory inspection. New optional-auth providers configured without a key are marked anonymous and can operate while storage is locked. Older optional-auth providers whose credential state is unknown fail conservatively when storage is inaccessible.
- After entering the API key, available models can be loaded from each provider
  and selected as the default; manual model or deployment IDs remain supported.
- First-run credential setup is non-blocking: no automatic keyring write test or unlock prompt on launch. The provider form explains the selected store and opens its drawer without discarding entered details or keys. Storage failures offer retry, platform-specific unlock help, and password-protected vault setup. Returning restores focus to **Save provider**; recovery never automatically saves the provider. Keyless local providers skip storage setup. The drawer unlocks selected vaults inline, hides verification details and destructive reset behind expandable sections, and the sidebar uses a neutral key icon with warning styling on access failures. Providers offers **Connect an application** when a provider exists and no application connections have been added.
- The first provider becomes the default. Deleting the default promotes the
  next provider. Only connections following the global default follow that change.
  Explicit connections retain an unavailable provider reference until edited;
  they never silently route that provider's requests elsewhere. Other selected
  providers remain callable with their prefixes, but the aggregate catalog fails
  until the unavailable provider is removed or replaced.
- Every provider has a globally unique, case-insensitive prefix of 1–64 lowercase
  letters, digits, or hyphens, starting with a letter or digit. Defaults are `oai`,
  `ant`, `gem`, `az`, `aws`, `or`, `ds`, `ollama`, and a display-name slug for
  compatible providers; collisions receive numbered suffixes. Prefix edits
  require confirmation because existing prefixed client model IDs break.
- With **Auto check availability** enabled in Settings → Server (the default),
  providers are checked the first time the Providers page is opened in an application
  session; each saved provider without a session result is checked once, with at most
  two checks running concurrently. Saving provider settings also starts a fresh check.
  Changes to the setting take effect after restart. The check sends a non-streaming
  chat request containing `Hi`
  to the saved default model with a 60-second timeout and a 1,024-token output limit.
  OpenAI and Azure use `max_completion_tokens`; other providers use `max_tokens`.
  Checks may incur provider charges or consume quota. They are not recorded as
  application traffic or in conversation logs. Results clear on provider edits,
  deletion, or restart. The result appears as **Available** or **Needs attention**
  with a relative timestamp; the icon refresh control retries a check. Only failures
  expose check details. Failures show safe diagnostics and HTTP status where available,
  not raw provider errors; failure does
  not necessarily mean the provider is down. A successful check does not test client
  configuration, application model policies, other models, endpoint capabilities,
  or streaming. Failed-check metadata is written to rotating, private JSONL files in
  `~/.agenthub/provider-checks/`; request/response bodies and credentials are never
  written there.
- Successful model catalogs are cached in memory for up to five minutes and
  shared across application listeners and the UI. Refresh bypasses the cache;
  provider edits/deletion invalidate it. Failures are not cached and a failed
  refresh invalidates the previous catalog. No provider credentials are cached.

Anthropic and Gemini currently translate non-streaming OpenAI chat requests.
Other listed providers use OpenAI-compatible pass-through. Provider capability
errors are returned explicitly instead of sending an invalid upstream request.

## OpenAI-compatible API

Each application-provider selection has three model-access modes. Connections
following the global default have one policy for their effective provider:

- **Default model only** (the default for new and migrated connections): only
  the effective provider's configured default model is listed and permitted.
- **Selected models**: load available models in the connection form and check
  the model IDs to allow. An empty selection blocks every model request.
- **All provider models**: discover the effective provider's complete model
  list using the five-minute cache, including new models after refresh or expiry. Discovery failures return
  `502 model_discovery_failed`; no broader-access fallback is used. Providers
  without a working model-list endpoint must use default-only or selected access.

`GET /v1/models` aggregates only enabled models from selected providers, discovers
catalogs concurrently, and identifies the owner of each model. With multiple
providers every returned ID has a prefix. If any required discovery fails, the
whole list fails explicitly rather than silently returning a partial catalog.
Every inference endpoint,
including streaming and multipart requests, rejects other models with
`403 model_not_allowed` before forwarding. JSON requests without a `model`
use the provider's default only if allowed for single-provider connections.
Multi-provider JSON requests must specify a prefixed model; missing or
unprefixed models return `400 model_prefix_required`. An unknown or unselected
prefix returns `403 provider_not_allowed`. Multipart requests must specify
exactly one nonempty `model` field. Invalid or uninspectable request bodies
return `400 invalid_request_error`.

Model selections are saved per provider and preserved while toggling provider
selection in the form. Empty selected-model policies require an explicit
“Intentionally block all models” choice. Connections using
the default provider follow changes to that provider; selected-model policies
continue to allow only their saved exact IDs, while all-model policies discover
the newly effective provider. Provider catalog membership does not guarantee
that a model supports a particular endpoint or that upstream access is granted.

The local API recognizes:

- `GET /v1/models`
- `POST /v1/chat/completions`
- `POST /v1/completions`
- `POST /v1/responses`
- `POST /v1/embeddings`
- `POST /v1/images/generations`
- `POST /v1/images/edits`
- `POST /v1/images/variations`
- `POST /v1/audio/speech`
- `POST /v1/audio/transcriptions`
- `POST /v1/audio/translations`

JSON and multipart requests are inspected for model access. Agenthub strips its
own prefix from the model before forwarding; only the first slash separates
the prefix, preserving upstream IDs such as `openai/gpt-4o`. Multipart fields
are rebuilt to rewrite only the model, preserving file contents and field headers.
Binary and server-sent-event responses pass through without conversion for
OpenAI-compatible providers. Streaming Anthropic and
Gemini translation is not yet supported. Image, audio, and embedding
availability depends on the selected upstream provider and model.

## Statistics

Request metadata is stored in SQLite and includes:

- Application, provider, upstream model, public prefixed model ID, endpoint, and modality
- HTTP status and categorized error
- Input and output tokens when reported by the provider
- Total duration, request bytes, response bytes, and timestamp

Streaming OpenAI-compatible chat requests ask the provider to include usage and
record usage events from the stream. Providers that do not report usage still
appear with zero token counts.

The overview displays request count, success rate, input/output tokens,
average latency, P95 latency, 30-day traffic, and recent requests. The Providers
page displays only total tokens across retained history and month tokens for
the current billing period. Each provider has a statistics icon linking to a
dedicated page with input, output, total tokens, average tokens per request,
and average output tokens per second for the billing period and retained history.
The billing start day is saved independently per provider (1–31, default 1);
shorter months use their last day. Changing it recalculates the billing period
without changing request history. Dates and billing boundaries use UTC.

Daily input/output consumption is shown for the latest days that fit the chart
(7–30 days), with exact counts and average output tokens/s on hover, keyboard
focus, or tap. Monthly input/output consumption covers the latest 12 calendar
months, including the partial current month. Dates without usage show zero.
Average tokens/request includes all recorded requests. Average output tokens/s
is the arithmetic mean of per-request output tokens divided by total request
duration, excluding zero-duration requests; it is not generation-only speed.
Statistics cover only traffic through agenthub. Metadata retention still applies:
previously pruned history cannot be recovered, and total tokens are not lifetime
totals when retention is limited.
Each application has a statistics page with an all-provider retained-history
summary, daily and monthly token charts, and retained-history details for each
provider used by that application. The provider breakdown follows the provider
recorded on each request, so it remains meaningful after provider selection changes.
Request dates use `yyyy-mm-dd` and durations use human-friendly units. The
request log auto-refreshes every 5 seconds by default. Use the Disable
auto-refresh button to pause updates, or Enable auto-refresh to resume.
Polling stops when leaving the page, and the text filter remains active during updates.
The request log can be filtered by its displayed metadata. Each log entry shows
input/output tokens for that request and the accumulated input/output totals.
Authentication failures are recorded without storing the supplied credential.

## Privacy and storage

The Settings page edits the automatic application port range, provider request
timeout, automatic provider availability checks, conversation logging, its
directory, retention and rotation size, and request metadata retention (shown as
Statistics data retention). Each field explains its purpose and relevant risks.
The directory can be entered manually or selected with a native folder picker.
The bind address is not editable in the UI and remains loopback-only.

Conversation logging is disabled by default and must be explicitly enabled in
Settings or `config.toml`. When enabled, request and response bodies are written
to rotated JSONL files with configurable retention. Bodies are never written to
SQLite. Streaming bodies are captured only when conversation logging is enabled.
Non-UTF-8 bodies, such as generated audio, are represented as base64 records.
Use a dedicated log directory: cleanup considers all `.jsonl` files in it.
Conversation logs are pruned on logging; request metadata is pruned at startup.
Reducing retention can permanently delete older data. The default rotation size
is 500 MB; existing explicitly configured sizes remain unchanged.

Settings edits preserve TOML comments, formatting, and unknown fields. External
file changes detected since opening Settings require reloading before saving.
Writes use a same-directory temporary file and atomic replacement, but cannot
prevent a non-cooperating editor from writing between the last check and replacement.
Symlinked configuration files must be edited manually, and mixed line endings
must be normalized before saving in Settings. An empty
`conversation_log_directory` uses the default directory. The directory is created
on logging and its writability is not checked when settings are saved.

- Selected `config.toml` (platform configuration directory by default): storage, server, privacy, and retention settings
- `<data folder>/agenthub.db` (`~/.agenthub` by default): provider metadata, applications, and request statistics
- `<data folder>/conversations/*.jsonl`: optional conversation logs unless a custom directory is set
- `<data folder>/.profile-id` and `agenthub.lock`: persistent profile identity and exclusive instance lock
- OS keyring: provider API credentials by default, namespaced by the folder's identity
- `<data folder>/credentials.vault`: optional password-encrypted provider credentials, bound to the profile identity
- `<data folder>/credential-backend`: selected credential storage backend (no secrets)

On upgrade, users should quit all old instances first. If the new database does
not exist, a SQLite snapshot (including committed WAL data) is copied from the
old configuration directory. Regular `.jsonl` files in the default log directory
are copied once, without overwriting files with matching names; symlinks are not
copied. Custom log directories are left unchanged. Old files are not deleted and old logs are not covered by cleanup in
the new directory; they may contain sensitive data. A conflicting filename stays
only in the old directory.

Configuration changes require an application restart. Settings distinguishes saved
values from the active values until restart; enabling or disabling conversation
logging also takes effect only after restart.
