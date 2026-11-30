import { mkdir } from "node:fs/promises";
import { expect, test, type Page } from "@playwright/test";

const directory = "website/public/videos";

// These overlays belong only to the recording, not to the application UI.
async function caption(page: Page, text: string) {
  await page.evaluate(text => {
    let banner = document.getElementById("recording-caption");
    if (!banner) {
      banner = document.createElement("div");
      banner.id = "recording-caption";
      banner.style.cssText = "position:fixed;bottom:12px;left:232px;right:16px;z-index:9999;background:#17201d;color:white;padding:12px 18px;border-radius:10px;font:16px system-ui;pointer-events:none;box-shadow:0 4px 20px #0003";
      document.body.append(banner);
    }
    banner.textContent = text;
  }, text);
  // Deliberate reading pauses, not synchronization: assertions wait for UI state.
  await page.waitForTimeout(1600);
}

test.beforeEach(async () => {
  await mkdir(directory, { recursive: true });
});

test.afterEach(async ({ page }, testInfo) => {
  const video = page.video()!;
  await page.context().close(); // Flush the recording before publishing it.
  if (testInfo.status === "passed") await video.saveAs(`${directory}/${testInfo.title}.webm`);
});

test("first-provider", async ({ page }) => {
  await page.goto("/providers?demoScenario=onboarding");
  await expect(page.getByRole("heading", { name: "Add your first provider" })).toBeVisible();
  await caption(page, "Browser demo · Add your first provider · All credentials and discovery are simulated");
  await page.getByRole("button", { name: "Add provider", exact: true }).click();
  await caption(page, "1. Choose the provider preset and confirm its endpoint.");
  await page.getByLabel("Provider type").selectOption("openai");
  await page.getByLabel("Display name").fill("OpenAI");
  await expect(page.getByLabel("Base URL")).toHaveValue("https://api.openai.com/v1");
  await caption(page, "2. Enter your provider API key. This recording uses an intentionally fake key.");
  await page.getByLabel("API key", { exact: true }).pressSequentially("sk_demo_not_a_real_key", { delay: 65 });
  await caption(page, "3. Load models, then enter or select the default model.");
  await page.getByRole("button", { name: "Load models" }).click();
  await expect(page.locator("#provider-models option")).toHaveCount(3);
  await page.getByLabel("Default model").fill("gpt-5-mini");
  await page.waitForTimeout(1000);
  await page.getByRole("button", { name: "Save provider" }).click();
  await expect(page.getByText("Default", { exact: true })).toBeVisible();
  await expect(page.getByRole("article")).toHaveCount(1);
  await caption(page, "4. Saved. The first provider becomes the default automatically. No real connection is made in this demo.");
  await page.screenshot({ path: `${directory}/first-provider.png` });
  await page.waitForTimeout(2200);
});

test("connect-an-application", async ({ page }) => {
  await page.goto("/applications");
  await expect(page.getByRole("heading", { name: "OpenCode", exact: true })).toBeVisible();
  await caption(page, "Browser demo · Connect an application · Endpoints and keys are simulated");
  await page.getByRole("button", { name: "Add application", exact: true }).click();
  await caption(page, "1. Give this connection a recognizable name.");
  await page.getByLabel("Application name").pressSequentially("Example client", { delay: 90 });
  await caption(page, "2. Follow the default provider, or pin this application to a specific provider.");
  await page.getByRole("combobox", { name: "Provider", exact: true }).selectOption("");
  await caption(page, "3. Choose which models the client may access. Here, allow only the default model.");
  await page.getByLabel("Model access").selectOption("defaultOnly");
  await page.getByRole("button", { name: "Create application" }).click();
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Example client" }) });
  await expect(card.getByText("http://localhost:43103/v1")).toBeVisible();
  await caption(page, "4. Saved. Each application has its own URL and key. Your allocated port may differ.");
  await page.screenshot({ path: `${directory}/connect-an-application.png` });
  await page.waitForTimeout(2200);
});

test("client-configuration", async ({ page }) => {
  await page.goto("/applications");
  const card = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "OpenCode", exact: true }) });
  await expect(card).toBeVisible();
  await caption(page, "Browser demo · Client configuration · No real terminal or proxy connection");
  await caption(page, "1. Copy the Base URL from your application's card.");
  await card.getByRole("button", { name: "Copy", exact: true }).nth(0).click();
  const baseUrl = await page.evaluate(() => navigator.clipboard.readText());
  expect(baseUrl).toBe("http://localhost:43100/v1");
  await caption(page, "2. Copy the generated application key — not the upstream provider key.");
  await card.getByRole("button", { name: "Copy", exact: true }).nth(1).click();
  const apiKey = await page.evaluate(() => navigator.clipboard.readText());
  expect(apiKey).toBe("ah_demo_opencode_not_a_real_key");
  await caption(page, "3. Paste these values into your client's OpenAI-compatible settings or environment.");
  await page.evaluate(({ baseUrl, apiKey }) => {
    const example = document.createElement("section");
    example.style.cssText = "position:fixed;top:190px;left:280px;right:40px;z-index:9998;background:#fff;padding:32px;border:2px solid #117d59;border-radius:12px;box-shadow:0 12px 48px #0003;color:#17201d;font:18px system-ui";
    const heading = document.createElement("h2");
    heading.textContent = "Example shell configuration (illustrative only)";
    const code = document.createElement("pre");
    code.style.cssText = "padding:24px;background:#17201d;color:#fff;white-space:pre-wrap;font:16px monospace;line-height:1.8";
    code.textContent = `export OPENAI_BASE_URL="${baseUrl}"\nexport OPENAI_API_KEY="${apiKey}"`;
    const note = document.createElement("p");
    note.textContent = "Use your own application's URL and key. Choose a model allowed by its model-access policy. This browser demo does not run a listener or send requests.";
    example.append(heading, code, note);
    document.body.append(example);
  }, { baseUrl, apiKey });
  await page.screenshot({ path: `${directory}/client-configuration.png` });
  await page.waitForTimeout(5000);
});
