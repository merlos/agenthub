import { expect, test } from "@playwright/test";

const captures = [
  { name: "overview", path: "/", heading: "Overview", readyText: "8,946" },
  { name: "applications", path: "/applications", heading: "Applications", readyText: "OpenCode" },
  { name: "opencode-statistics", path: "/applications/demo-opencode/stats", heading: "OpenCode statistics", readyText: "Usage by provider", fullPage: true },
  { name: "providers", path: "/providers", heading: "Providers", readyText: "OpenAI" },
  { name: "openai-statistics", path: "/providers/demo-openai/stats", heading: "OpenAI statistics", readyText: "Current billing period" },
  { name: "request-logs", path: "/logs", heading: "Request logs", readyText: "gpt-5-mini" },
  { name: "settings", path: "/settings", heading: "Settings", readyText: "~/.config/agenthub-demo/config.toml", fullPage: true },
] as const;

for (const capture of captures) {
  test(`capture ${capture.name}`, async ({ page }) => {
    await page.goto(capture.path);
    await expect(page.getByRole("heading", { level: 1, name: capture.heading })).toBeVisible();
    await expect(page.getByText(capture.readyText, { exact: false }).first()).toBeVisible();
    if ("fullPage" in capture && capture.fullPage) {
      await page.locator("aside").evaluate((sidebar) => {
        sidebar.style.height = `${document.documentElement.scrollHeight}px`;
        sidebar.style.position = "absolute";
      });
    }
    await page.screenshot({ path: `docs/assets/${capture.name}.png`, fullPage: "fullPage" in capture && capture.fullPage });
  });
}
