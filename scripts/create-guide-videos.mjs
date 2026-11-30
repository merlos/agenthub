import { access } from "node:fs/promises";
import { spawnSync } from "node:child_process";

const directory = "website/public/videos";
const names = ["first-provider", "connect-an-application", "client-configuration"];

for (const name of names) {
  const input = `${directory}/${name}.webm`;
  await access(input);
  const result = spawnSync("ffmpeg", [
    "-hide_banner", "-loglevel", "error", "-y", "-i", input,
    "-an", "-c:v", "libx264", "-crf", "23", "-pix_fmt", "yuv420p",
    "-movflags", "+faststart", `${directory}/${name}.mp4`,
  ], { stdio: "inherit" });
  if (result.error?.code === "ENOENT") {
    console.error("FFmpeg is required for MP4 output. Install it and ensure `ffmpeg` is on PATH.");
    process.exit(1);
  }
  if (result.error || result.status !== 0) {
    console.error(`Unable to convert ${input}.`);
    process.exit(1);
  }
}
