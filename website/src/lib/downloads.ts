export const releasesUrl = "https://github.com/merlos/agenthub/releases";
export const latestReleaseApi = "https://api.github.com/repos/merlos/agenthub/releases/latest";

export type Platform = "windows" | "macos" | "linux";
export type PackageId = "windows-x64" | "windows-arm64" | "macos-x64" | "macos-arm64" | "debian-x64" | "debian-arm64" | "arch";
export interface Release {
  version: string;
  publishedAt: string;
  url: string;
  downloads: Partial<Record<PackageId, { url: string; checksum?: string }>>;
}

const packagePatterns: Record<PackageId, RegExp> = {
  "windows-x64": /^agenthub-.+-windows-x86_64\.msi$/,
  "windows-arm64": /^agenthub-.+-windows-aarch64\.msi$/,
  "macos-x64": /^agenthub-.+-macos-x86_64\.dmg$/,
  "macos-arm64": /^agenthub-.+-macos-aarch64\.dmg$/,
  "debian-x64": /^agenthub-.+-debian-amd64\.deb$/,
  "debian-arm64": /^agenthub-.+-debian-arm64\.deb$/,
  arch: /^agenthub-.+-1-arch\.src\.tar\.gz$/,
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isReleaseUrl(value: unknown): value is string {
  return typeof value === "string" && /^https:\/\/github\.com\/merlos\/agenthub\/releases\/(?:tag|download)\/[^\s]+$/.test(value);
}

export function parseRelease(value: unknown): Release {
  if (!isRecord(value) || value.draft !== false || value.prerelease !== false ||
      typeof value.tag_name !== "string" || !value.tag_name.trim() ||
      typeof value.published_at !== "string" || !Number.isFinite(Date.parse(value.published_at)) ||
      !isReleaseUrl(value.html_url) || !Array.isArray(value.assets)) {
    throw new Error("Invalid release metadata");
  }
  const assets = value.assets.filter((asset): asset is { name: string; browser_download_url: string } =>
    isRecord(asset) && typeof asset.name === "string" && isReleaseUrl(asset.browser_download_url));
  const downloads: Release["downloads"] = {};
  for (const [id, pattern] of Object.entries(packagePatterns)) {
    const asset = assets.find((candidate) => pattern.test(candidate.name));
    if (asset) {
      const checksum = assets.find((candidate) => candidate.name === `${asset.name}.sha256`);
      downloads[id as PackageId] = {
        url: asset.browser_download_url,
        ...(checksum ? { checksum: checksum.browser_download_url } : {}),
      };
    }
  }
  return { version: value.tag_name, publishedAt: value.published_at, url: value.html_url, downloads };
}

export function detectPlatform(userAgent: string): Platform | null {
  // Mobile devices are not supported, including iPads using a macOS user agent.
  if (/Android|iPhone|iPad|iPod|Mobile/i.test(userAgent)) return null;
  if (/Windows/i.test(userAgent)) return "windows";
  if (/Macintosh|Mac OS X/i.test(userAgent)) return "macos";
  if (/Linux/i.test(userAgent)) return "linux";
  return null;
}

export async function fetchLatestRelease(fetcher: typeof fetch): Promise<Release | null> {
  const response = await fetcher(latestReleaseApi, {
    headers: { Accept: "application/vnd.github+json" },
    signal: AbortSignal.timeout(10000),
  });
  if (response.status === 404) return null;
  if (!response.ok) throw new Error("Release lookup failed");
  return parseRelease(await response.json());
}

export async function initializeDownloads(root: HTMLElement, userAgent: string, fetcher: typeof fetch): Promise<void> {
  const platform = detectPlatform(userAgent);
  const cards = root.querySelectorAll<HTMLElement>("[data-platform]");
  const platformList = root.querySelector<HTMLElement>("[data-platform-list]")!;
  const otherPlatforms = root.querySelector<HTMLButtonElement>("[data-other-platforms]")!;
  cards.forEach((card) => {
    if (card.dataset.platform === platform) {
      card.classList.add("recommended");
      card.parentElement!.prepend(card);
      card.querySelector<HTMLElement>("[data-recommendation]")!.hidden = false;
    } else if (platform) {
      card.hidden = true;
    }
  });
  if (platform) {
    platformList.classList.add("has-recommendation");
    otherPlatforms.hidden = false;
    otherPlatforms.addEventListener("click", () => {
      const expanded = otherPlatforms.getAttribute("aria-expanded") === "true";
      cards.forEach((card) => { if (!card.classList.contains("recommended")) card.hidden = expanded; });
      otherPlatforms.setAttribute("aria-expanded", String(!expanded));
      otherPlatforms.textContent = expanded ? "Install for another operating system" : "Hide other operating systems";
    });
  }
  const status = root.querySelector<HTMLElement>("[data-release-status]")!;
  const finishUnavailable = (message: string) => {
    status.textContent = message;
    root.querySelectorAll<HTMLElement>("[data-package-status]").forEach((label) => {
      label.textContent = "Check GitHub Releases for downloads.";
    });
    root.setAttribute("aria-busy", "false");
  };
  try {
    const release = await fetchLatestRelease(fetcher);
    if (!release) {
      finishUnavailable("No stable release is available yet. Visit GitHub Releases or build from source.");
      return;
    }
    status.textContent = "Latest stable release";
    root.querySelector<HTMLElement>("[data-release-details]")!.hidden = false;
    root.querySelector<HTMLElement>("[data-version]")!.textContent = release.version;
    const date = root.querySelector<HTMLTimeElement>("[data-release-date]")!;
    date.dateTime = release.publishedAt;
    date.textContent = new Intl.DateTimeFormat("en", {
      year: "numeric", month: "long", day: "numeric", timeZone: "UTC",
    }).format(new Date(release.publishedAt));
    root.querySelector<HTMLAnchorElement>("[data-release-notes]")!.href = release.url;
    root.querySelectorAll<HTMLElement>("[data-package]").forEach((item) => {
      const download = release.downloads[item.dataset.package as PackageId];
      const label = item.querySelector<HTMLElement>("[data-package-status]")!;
      if (!download) {
        label.textContent = "Not available yet for this release.";
        return;
      }
      label.hidden = true;
      const link = item.querySelector<HTMLAnchorElement>("[data-download]")!;
      link.href = download.url;
      link.hidden = false;
      link.addEventListener("click", () => {
        const nextStep = document.querySelector<HTMLElement>("[data-next-step]");
        nextStep?.classList.add("download-started");
      });
      if (download.checksum) {
        const checksum = item.querySelector<HTMLAnchorElement>("[data-checksum]")!;
        checksum.href = download.checksum;
        checksum.hidden = false;
      }
    });
    root.setAttribute("aria-busy", "false");
  } catch {
    finishUnavailable("Could not load the latest release. Download it directly from GitHub Releases.");
  }
}
