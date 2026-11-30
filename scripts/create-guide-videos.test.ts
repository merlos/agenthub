import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { access, spawnSync } = vi.hoisted(() => ({ access: vi.fn(), spawnSync: vi.fn() }));
vi.mock("node:fs/promises", () => ({ access }));
vi.mock("node:child_process", () => ({ spawnSync }));

describe("guide video conversion", () => {
  beforeEach(() => {
    vi.resetModules();
    vi.resetAllMocks();
    access.mockResolvedValue(undefined);
    spawnSync.mockReturnValue({ status: 0 });
    vi.spyOn(console, "error").mockImplementation(() => {});
    vi.spyOn(process, "exit").mockImplementation(() => { throw new Error("exit"); });
  });
  afterEach(() => vi.restoreAllMocks());
  const run = () => import("./create-guide-videos.mjs");

  it("converts all walkthroughs to silent, browser-compatible MP4s", async () => {
    await run();
    expect(spawnSync).toHaveBeenCalledTimes(3);
    for (const name of ["first-provider", "connect-an-application", "client-configuration"]) {
      expect(access).toHaveBeenCalledWith(`website/public/videos/${name}.webm`);
      expect(spawnSync).toHaveBeenCalledWith("ffmpeg", [
        "-hide_banner", "-loglevel", "error", "-y", "-i", `website/public/videos/${name}.webm`,
        "-an", "-c:v", "libx264", "-crf", "23", "-pix_fmt", "yuv420p",
        "-movflags", "+faststart", `website/public/videos/${name}.mp4`,
      ], { stdio: "inherit" });
    }
  });

  it("stops before conversion if a recording is missing", async () => {
    access.mockRejectedValue(new Error("missing recording"));
    await expect(run()).rejects.toThrow("missing recording");
    expect(spawnSync).not.toHaveBeenCalled();
  });

  it("explains how to install a missing FFmpeg", async () => {
    spawnSync.mockReturnValue({ error: { code: "ENOENT" }, status: null });
    await expect(run()).rejects.toThrow("exit");
    expect(console.error).toHaveBeenCalledWith(expect.stringContaining("FFmpeg is required"));
    expect(process.exit).toHaveBeenCalledWith(1);
  });

  it.each([
    { error: { code: "EACCES" }, status: null },
    { status: 1 },
  ])("stops on conversion errors: %j", async result => {
    spawnSync.mockReturnValue(result);
    await expect(run()).rejects.toThrow("exit");
    expect(console.error).toHaveBeenCalledWith("Unable to convert website/public/videos/first-provider.webm.");
    expect(process.exit).toHaveBeenCalledWith(1);
    expect(spawnSync).toHaveBeenCalledTimes(1);
  });
});
