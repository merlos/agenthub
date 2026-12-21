import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  test: {
    include: ["src/**/*.test.{ts,tsx}", "website/src/**/*.test.ts", "scripts/**/*.test.{ts,mjs}"],
    environment: "jsdom",
    setupFiles: ["./src/test/setup.ts"],
    coverage: {
      provider: "v8",
      reporter: ["text", "html"],
      include: ["src/**/*.{ts,tsx}", "website/src/lib/**/*.ts", "scripts/render-aur.mjs", "scripts/release-utils.mjs", "scripts/package.mjs", "scripts/check-release.mjs", "scripts/prepare-release.mjs", "scripts/create-guide-videos.mjs"],
      exclude: ["src/main.tsx", "src/types.ts", "src/test/**", "**/*.test.{ts,tsx}"],
      thresholds: { statements: 100, branches: 100, functions: 100, lines: 100 },
    },
  },
});
