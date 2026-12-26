# agenthub

Agenthub is a Tauri desktop gateway that gives local applications isolated,
OpenAI-compatible endpoints while keeping provider credentials in one place.

**[Website and documentation](https://merlos.github.io/agenthub/)**

![Agenthub demo showing the overview, applications, providers, statistics, request logs, and settings](docs/assets/agenthub-demo.gif)

## Run headless

After configuring and enabling an application in the desktop app, quit the app
and run `agenthub --headless` as the same user. The gateway runs in the foreground
and prints request metadata; press Ctrl+C to stop it. Provider credentials still
require access to the user's OS keyring. See the [headless guide](https://merlos.github.io/agenthub/docs/reference/headless/) for limitations and service considerations.

## Use a custom configuration

Use `--config` to select an existing TOML file for the desktop or headless mode:

```sh
agenthub --config /path/to/config.toml
agenthub --headless --config /path/to/config.toml
```

Without this option, Agenthub uses its default configuration.
Set `storage.data_directory` in the selected config to define specific providers.
See the [configuration guide](https://merlos.github.io/agenthub/docs/reference/configuration/) for details.

## Development

Requirements: a supported Node.js release (22.12+, 24, or 26+), Rust stable, and the [Tauri 2 system
dependencies](https://v2.tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev
```

For frontend-only development, run `npm run dev`. Build with `npm run build`.
The combined frontend test suite includes website download logic and needs
both dependency sets, because the website TypeScript config extends Astro:

```bash
npm ci
npm ci --prefix website
npm test
```

The Astro marketing site and Starlight documentation live in `website/`. Run
`npm install --prefix website` once, then use `npm run website:dev` or
`npm run website:build` from the repository root.
Website type checking includes its colocated tests, so root dependencies
(including Vitest) must also be installed before building the website.

### Marketing demo

Run `npm run demo` to serve a browser-only version populated with realistic fake
providers, applications, traffic, request logs, and usage statistics. It is
intended for screenshots and video recordings and supports in-memory UI edits.
The demo does not invoke Tauri, access the keyring or database, contact provider
APIs, or start local proxy listeners. All changes disappear when the page is
reloaded, and every displayed credential is deliberately fake.

Useful capture routes include `/`, `/applications`, `/providers`,
`/providers/demo-openai/stats`, `/logs`, and `/settings`. Use a `1220×790`
viewport to match the default desktop window. When adding or changing a
UI-visible feature, data contract, or workflow, update `src/demoApi.ts` so the
demo remains representative.

Generate the README screenshots and animated slideshow with Playwright and
ImageMagick:

```bash
npm run screenshots:install # first run only
npm run screenshots:all
```

The command starts the demo server automatically, writes the individual PNGs
to `docs/assets/`, and creates `docs/assets/agenthub-demo.gif`. ImageMagick's
`magick` command must be available to build the GIF.

Generate the three getting-started video walkthroughs with the same browser demo:

```bash
npm run screenshots:install # first run only
npm run videos
```

FFmpeg (with the `libx264` encoder) must be on PATH for MP4 conversion.
Playwright records silent WebM videos with on-screen instructions and poster
PNGs; FFmpeg also produces MP4s for broad browser support. All outputs go to
`website/public/videos/` and are embedded in the getting-started documentation.
Recordings include a smoothly moving cursor, a contrasting target highlight,
a pause before each action, and a click pulse. These overlays are injected only
by the video tests; the application and regular screenshots remain unchanged.
The client-configuration clip shows an illustrative shell snippet, not a real
terminal session or successful proxy request.

The first-provider clip opens `/providers?demoScenario=onboarding`, which starts
with no providers, applications, or traffic. The first saved provider becomes
default automatically. This scenario is recognized only by the browser-demo
API; normal demo routes keep the populated marketing fixtures, and the desktop
application ignores the flag. Each recording uses a fresh browser context.
The application clip uses the populated demo and creates an additional client;
its allocated port differs from the existing OpenCode example.

Existing screenshots under `website/public/screenshots/` are reused in the
guides with descriptive captions. `npm run screenshots:all` refreshes those
website copies as well as the README assets.

<details>
<summary>View full-quality screenshots</summary>

| Overview | Applications |
| --- | --- |
| [![Overview](docs/assets/overview.png)](docs/assets/overview.png) | [![Applications](docs/assets/applications.png)](docs/assets/applications.png) |

| Providers | Provider statistics |
| --- | --- |
| [![Providers](docs/assets/providers.png)](docs/assets/providers.png) | [![OpenAI statistics](docs/assets/openai-statistics.png)](docs/assets/openai-statistics.png) |

| Request logs | Settings |
| --- | --- |
| [![Request logs](docs/assets/request-logs.png)](docs/assets/request-logs.png) | [![Settings](docs/assets/settings.png)](docs/assets/settings.png) |

</details>

## Releases

Publishing a manually created GitHub Release for a `vX.Y.Z` tag builds Windows
MSI, macOS DMG, and Debian DEB installers for x64 and ARM64, plus the Arch source
package, and attaches them to that release without changing its metadata.
See [HOW-TO-RELEASE.md](HOW-TO-RELEASE.md) for versioning, signing secrets,
verification, and recovery instructions.

## Arch source packaging

On Arch Linux, from the repository root:

```bash
npm run package:source
npm run package:aur
```

This creates `artifacts/aur/agenthub-<version>-1.src.tar.gz`, including the
PKGBUILD, `.SRCINFO`, and application sources. Nothing is published to AUR,
and no application binary is compiled. `makepkg` must be installed.
`package:source` archives committed `HEAD`, not uncommitted changes.

To build and install, extract the source package, enter its `agenthub/`
directory, and run `makepkg -si`. npm and Cargo dependencies require network
access.

## Connecting a client

1. Add a provider, then add an application in agenthub.
2. Copy the application's base URL and generated key.
3. Configure the client as an OpenAI-compatible service. For example:

```text
OPENAI_BASE_URL=http://localhost:43100/v1
OPENAI_API_KEY=ah_...
```

Every application has its own port and key. Provider keys are stored in the
operating system keyring by default, or in an explicitly selected password-protected
local vault, and are never returned to the frontend. The vault starts locked after
restart and cannot be unlocked in headless mode.

Advanced settings are in `~/.config/agenthub/config.toml` on Linux (the
platform configuration directory is used on macOS and Windows).

## Advanced configuration

Agenthub creates this file on first launch. Use Settings or edit it directly, then restart Agenthub:

```toml
[server]
bind = "127.0.0.1"
port_start = 43100
port_end = 43999
# Maximum time to wait for a provider response, in seconds.
# Increase this for slow local models. Default: 1800 (30 minutes).
request_timeout_seconds = 1800

[privacy]
log_conversations = false
# conversation_log_directory = "/path/to/logs"
conversation_retention_days = 30
conversation_max_file_mb = 500

[retention]
# Zero retains request metadata indefinitely.
request_metadata_days = 0
```

The database is stored at `~/.agenthub/agenthub.db`; default conversation logs
are stored in `~/.agenthub/conversations/`. Conversation logs can contain
sensitive prompts and responses. They are disabled by default and, when enabled,
are stored as rotated JSONL files rather than in the Agenthub database. The
rotation size defaults to 500 MB; existing explicitly configured sizes are not
changed.

When upgrading, quit all older Agenthub instances first. If the new database does
not already exist, Agenthub copies a SQLite snapshot of the old database from the
configuration directory. Regular `.jsonl` files from the default log directory
are copied once without overwriting existing files; symlinks are not copied.
Originals remain in the old location, including any sensitive logs, and are not
subject to cleanup in the new directory. If a name already exists in the new
folder, the old file remains only in the old folder. Check both locations before
manually removing old data. Custom log directories stay unchanged.

## Supported endpoints

Agenthub exposes models, chat completions, legacy completions, responses,
embeddings, image generation/editing/variations, and audio speech,
transcription, and translation routes. A route works when the selected provider
and model support that modality. See [`APP.md`](APP.md) for the detailed support
and limitation matrix.

## License

Agenthub is distributed under the GNU General Public License, version 3 or later
(`GPL-3.0-or-later`). See [LICENSE](LICENSE) for the full terms. 
