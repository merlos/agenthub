import { defineConfig } from "@playwright/test";
import screenshots from "./playwright.config";

export default defineConfig({
  ...screenshots,
  testMatch: "guide-videos.ts",
  outputDir: "artifacts/playwright-videos",
  timeout: 90_000, // Reading pauses and pointer animations are intentional.
  use: {
    ...screenshots.use,
    video: { mode: "on", size: { width: 1220, height: 790 } },
    permissions: ["clipboard-read", "clipboard-write"],
  },
});
