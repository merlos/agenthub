import { describe, expect, it, vi } from "vitest";
import { detectPlatform, fetchLatestRelease, initializeDownloads, latestReleaseApi, parseRelease, releasesUrl } from "./downloads";

const names = [
  "agenthub-0.2.0-windows-x86_64.msi", "agenthub-0.2.0-windows-aarch64.msi",
  "agenthub-0.2.0-macos-x86_64.dmg", "agenthub-0.2.0-macos-aarch64.dmg",
  "agenthub-0.2.0-debian-amd64.deb", "agenthub-0.2.0-debian-arm64.deb",
  "agenthub-0.2.0-1-arch.src.tar.gz",
];
const url = (name: string) => `${releasesUrl}/download/v0.2.0/${name}`;
const asset = (name: string) => ({ name, browser_download_url: url(name) });
const metadata = (overrides: Record<string, unknown> = {}) => ({
  tag_name: "v0.2.0", published_at: "2026-11-27T23:30:00Z",
  html_url: `${releasesUrl}/tag/v0.2.0`, draft: false, prerelease: false,
  assets: names.flatMap((name) => [asset(name), asset(`${name}.sha256`)]),
  ...overrides,
});
const response = (data: unknown, status = 200) => vi.fn().mockResolvedValue({
  status, ok: status === 200, json: vi.fn().mockResolvedValue(data),
});

function fixture() {
  const root = document.createElement("div");
  root.setAttribute("aria-busy", "true");
  root.innerHTML = `
    <p data-release-status>Loading</p>
    <div data-release-details hidden><b data-version></b><time data-release-date></time><a data-release-notes></a></div>
    <div class="cards" data-platform-list>
      ${["windows", "macos", "linux"].map((platform) => `<section data-platform="${platform}">
        <span data-recommendation hidden></span>
      </section>`).join("")}
    </div>
    <button data-other-platforms aria-expanded="false" hidden>Install for another operating system</button>
    ${["windows-x64", "windows-arm64", "macos-x64", "macos-arm64", "debian-x64", "debian-arm64", "arch"].map((id) => `
      <div data-package="${id}"><p data-package-status>Loading</p><a data-download hidden></a><a data-checksum hidden></a></div>
    `).join("")}
  `;
  return root;
}

describe("release metadata", () => {
  it("matches every supported package and its checksum", () => {
    const release = parseRelease(metadata());
    expect(release.version).toBe("v0.2.0");
    expect(release.publishedAt).toBe("2026-11-27T23:30:00Z");
    expect(release.url).toBe(`${releasesUrl}/tag/v0.2.0`);
    expect(Object.keys(release.downloads)).toHaveLength(7);
    expect(Object.values(release.downloads).map((download) => download!.url)).toEqual(names.map(url));
    expect(Object.values(release.downloads).map((download) => download!.checksum)).toEqual(names.map((name) => url(`${name}.sha256`)));
  });

  it("handles partial releases, missing checksums, and ignores unrelated or unsafe assets", () => {
    expect(parseRelease(metadata({ assets: [
      asset(names[0]), asset("SIGNING.txt"), asset("agenthub-0.2.0.tar.gz"),
      null, 3, {}, { name: 42 }, { name: names[1], browser_download_url: false },
      { name: names[2], browser_download_url: "https://example.com/file" },
      { name: names[3], browser_download_url: "javascript:alert(1)" },
    ] })).downloads).toEqual({ "windows-x64": { url: url(names[0]) } });
    expect(parseRelease(metadata({ assets: [] })).downloads).toEqual({});
  });

  it.each([
    null, "bad", {},
    metadata({ draft: true }), metadata({ prerelease: true }),
    metadata({ tag_name: 1 }), metadata({ tag_name: " " }),
    metadata({ published_at: null }), metadata({ published_at: "invalid" }),
    metadata({ html_url: null }), metadata({ html_url: "https://github.com/other/repo/releases/tag/v1" }),
    metadata({ assets: null }),
  ])("rejects invalid or non-stable release metadata %#", (data) => {
    expect(() => parseRelease(data)).toThrow("Invalid release metadata");
  });
});

describe("desktop platform detection", () => {
  it.each([
    ["Mozilla/5.0 (Windows NT 10.0; Win64; x64)", "windows"],
    ["Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", "macos"],
    ["Mozilla/5.0 (X11; Linux x86_64)", "linux"],
    ["Mozilla/5.0 (X11; Linux aarch64)", "linux"],
    ["Mozilla/5.0 (Linux; Android 14)", null],
    ["Mozilla/5.0 (iPhone; CPU iPhone OS)", null],
    ["Mozilla/5.0 (iPad; CPU OS)", null],
    ["Mozilla/5.0 (iPod)", null],
    ["Mozilla/5.0 (Macintosh; Intel Mac OS X) Mobile/15E148", null],
    ["Mozilla/5.0 (CrOS x86_64)", null], ["", null],
  ])("detects %s as %s", (agent, platform) => {
    expect(detectPlatform(agent)).toBe(platform);
  });
});

describe("latest release request", () => {
  it("fetches live metadata without credentials and with a timeout", async () => {
    const fetcher = response(metadata());
    expect(await fetchLatestRelease(fetcher)).toEqual(parseRelease(metadata()));
    expect(fetcher).toHaveBeenCalledWith(latestReleaseApi, {
      headers: { Accept: "application/vnd.github+json" }, signal: expect.any(AbortSignal),
    });
  });
  it("returns no release on 404", async () => {
    expect(await fetchLatestRelease(response(null, 404))).toBeNull();
  });
  it("rejects API errors, network failures, and invalid JSON", async () => {
    await expect(fetchLatestRelease(response(null, 403))).rejects.toThrow("Release lookup failed");
    await expect(fetchLatestRelease(vi.fn().mockRejectedValue(new Error("Network")))).rejects.toThrow("Network");
    await expect(fetchLatestRelease(vi.fn().mockResolvedValue({
      status: 200, ok: true, json: vi.fn().mockRejectedValue(new Error("JSON")),
    }))).rejects.toThrow("JSON");
  });
});

describe("download page", () => {
  it.each(["Windows", "Macintosh", "Linux"])("promotes %s and initially hides other platforms", async (agent) => {
    const root = fixture();
    await initializeDownloads(root, agent, response(metadata()));
    const platform = detectPlatform(agent);
    expect(root.querySelector(".cards")!.firstElementChild!.getAttribute("data-platform")).toBe(platform);
    expect(root.querySelectorAll("[data-platform]")).toHaveLength(3);
    expect(root.querySelectorAll(".recommended")).toHaveLength(1);
    expect(root.querySelector<HTMLElement>(".recommended [data-recommendation]")!.hidden).toBe(false);
    expect(root.querySelectorAll<HTMLElement>("[data-platform]:not(.recommended)")[0].hidden).toBe(true);
    expect(root.querySelector<HTMLButtonElement>("[data-other-platforms]")!.hidden).toBe(false);
  });
  it("reveals and hides other operating systems on request", async () => {
    const root = fixture();
    await initializeDownloads(root, "Windows", response(metadata()));
    const button = root.querySelector<HTMLButtonElement>("[data-other-platforms]")!;
    button.click();
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(button.textContent).toBe("Hide other operating systems");
    root.querySelectorAll<HTMLElement>("[data-platform]").forEach((card) => expect(card.hidden).toBe(false));
    button.click();
    expect(button.getAttribute("aria-expanded")).toBe("false");
    expect(button.textContent).toBe("Install for another operating system");
    expect(root.querySelectorAll<HTMLElement>("[data-platform]:not(.recommended)")[0].hidden).toBe(true);
  });
  it("does not recommend a platform for unsupported devices", async () => {
    const root = fixture();
    await initializeDownloads(root, "iPad", response(metadata()));
    expect(root.querySelector(".recommended")).toBeNull();
    expect(root.querySelector(".cards")!.firstElementChild!.getAttribute("data-platform")).toBe("windows");
    root.querySelectorAll<HTMLElement>("[data-platform]").forEach((card) => expect(card.hidden).toBe(false));
    expect(root.querySelector<HTMLButtonElement>("[data-other-platforms]")!.hidden).toBe(true);
  });
  it("displays the version, UTC publication date, release notes, downloads, and checksums", async () => {
    const root = fixture();
    await initializeDownloads(root, "Linux", response(metadata()));
    expect(root.getAttribute("aria-busy")).toBe("false");
    expect(root.querySelector("[data-release-status]")!.textContent).toBe("Latest stable release");
    expect(root.querySelector<HTMLElement>("[data-release-details]")!.hidden).toBe(false);
    expect(root.querySelector("[data-version]")!.textContent).toBe("v0.2.0");
    const time = root.querySelector("time")!;
    expect(time.dateTime).toBe("2026-11-27T23:30:00Z");
    expect(time.textContent).toBe("November 27, 2026");
    expect(root.querySelector<HTMLAnchorElement>("[data-release-notes]")!.href).toBe(`${releasesUrl}/tag/v0.2.0`);
    root.querySelectorAll<HTMLElement>("[data-package]").forEach((item, index) => {
      expect(item.querySelector<HTMLElement>("[data-package-status]")!.hidden).toBe(true);
      expect(item.querySelector<HTMLAnchorElement>("[data-download]")!.href).toBe(url(names[index]));
      expect(item.querySelector<HTMLAnchorElement>("[data-checksum]")!.href).toBe(url(`${names[index]}.sha256`));
      expect(item.querySelector<HTMLElement>("[data-download]")!.hidden).toBe(false);
      expect(item.querySelector<HTMLElement>("[data-checksum]")!.hidden).toBe(false);
    });
  });
  it("highlights the documentation step after a download starts", async () => {
    const root = fixture();
    const nextStep = document.createElement("section");
    nextStep.dataset.nextStep = "";
    document.body.append(root, nextStep);
    await initializeDownloads(root, "Windows", response(metadata()));
    const download = root.querySelector<HTMLAnchorElement>("[data-download]")!;
    download.addEventListener("click", (event) => event.preventDefault());
    download.click();
    expect(nextStep.classList.contains("download-started")).toBe(true);
    root.remove();
    nextStep.remove();
  });
  it("keeps unavailable packages and missing checksums unlinked", async () => {
    const root = fixture();
    await initializeDownloads(root, "", response(metadata({ assets: [asset(names[0])] })));
    expect(root.querySelector<HTMLElement>("[data-checksum]")!.hidden).toBe(true);
    const missing = root.querySelector('[data-package="arch"]')!;
    expect(missing.querySelector("[data-package-status]")!.textContent).toBe("Not available yet for this release.");
    expect(missing.querySelector<HTMLElement>("[data-download]")!.hidden).toBe(true);
    expect(missing.querySelector("[data-download]")!.hasAttribute("href")).toBe(false);
  });
  it.each([
    [response(null, 404), "No stable release is available yet."],
    [response(null, 429), "Could not load the latest release."],
    [response({}), "Could not load the latest release."],
    [vi.fn().mockRejectedValue(new Error("Timeout")), "Could not load the latest release."],
  ])("shows a useful fallback without broken links %#", async (fetcher, message) => {
    const root = fixture();
    await initializeDownloads(root, "Windows", fetcher);
    expect(root.getAttribute("aria-busy")).toBe("false");
    expect(root.querySelector("[data-release-status]")!.textContent).toContain(message);
    expect(root.querySelector<HTMLElement>("[data-release-details]")!.hidden).toBe(true);
    root.querySelectorAll<HTMLElement>("[data-package-status]").forEach((label) => {
      expect(label.textContent).toBe("Check GitHub Releases for downloads.");
    });
    expect(root.querySelector("[data-download][href]")).toBeNull();
  });
});
