import { mkdir } from "node:fs/promises";
import { expect, test, type Locator, type Page } from "@playwright/test";

const directory = "website/public/videos";

// Chromium's native cursor is not recorded. These non-interactive overlays
// make the next action visible without changing the app or its focus behavior.
async function act(page: Page, target: Locator, action: () => Promise<unknown>) {
  await expect(target).toBeVisible();
  await expect(target).toBeEnabled();
  await target.scrollIntoViewIfNeeded();
  const box = (await target.boundingBox())!;
  const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await page.evaluate(async ({ box, point }) => {
    const cursor = document.getElementById("recording-cursor")!;
    const highlight = document.getElementById("recording-target")!;
    Object.assign(highlight.style, {
      left: `${box.x - 6}px`, top: `${box.y - 6}px`,
      width: `${box.width + 12}px`, height: `${box.height + 12}px`,
      opacity: "1",
    });
    const destination = `translate(${point.x}px, ${point.y}px)`;
    const movement = cursor.animate([
      { transform: cursor.style.transform }, { transform: destination },
    ], { duration: 650, easing: "ease-in-out" });
    await movement.finished;
    cursor.style.transform = destination;
    movement.cancel();
  }, { box, point });
  await page.mouse.move(point.x, point.y);
  await expect(page.locator("#recording-cursor")).toBeVisible();
  await expect(page.locator("#recording-target")).toHaveCSS("opacity", "1");
  // Give viewers time to identify the target before the action.
  await page.waitForTimeout(650);
  await page.evaluate(point => {
    const pulse = document.getElementById("recording-click")!;
    pulse.style.left = `${point.x}px`;
    pulse.style.top = `${point.y}px`;
    pulse.animate([
      { transform: "translate(-50%, -50%) scale(0.4)", opacity: 1 },
      { transform: "translate(-50%, -50%) scale(2.4)", opacity: 0 },
    ], { duration: 500, easing: "ease-out" });
  }, point);
  await action();
  await page.waitForTimeout(550);
  await page.locator("#recording-target").evaluate(element => { element.style.opacity = "0"; });
}

const click = (page: Page, target: Locator) => act(page, target, () => target.click());
const fill = (page: Page, target: Locator, value: string) => act(page, target, async () => {
  await target.click();
  await target.fill(value);
});
const type = (page: Page, target: Locator, value: string, delay: number) => act(page, target, async () => {
  await target.click();
  await target.pressSequentially(value, { delay });
});
const select = (page: Page, target: Locator, value: string) => act(page, target, async () => {
  await target.focus();
  await target.selectOption(value);
});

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

test.beforeEach(async ({ page }) => {
  await mkdir(directory, { recursive: true });
  await page.addInitScript(() => {
    document.addEventListener("DOMContentLoaded", () => {
      const cursor = document.createElement("div");
      cursor.id = "recording-cursor";
      cursor.setAttribute("aria-hidden", "true");
      cursor.style.cssText = "position:fixed;left:0;top:0;width:28px;height:36px;transform:translate(270px,110px);z-index:2147483647;pointer-events:none;filter:drop-shadow(0 2px 3px #0008)";
      cursor.innerHTML = '<svg xmlns="http://www.w3.org/2000/svg" width="28" height="36" viewBox="0 0 28 36"><path d="M2 2 L2 27 L9 21 L15 33 L21 30 L15 18 L25 18 Z" fill="#17201d" stroke="#fff" stroke-width="2.5" stroke-linejoin="round"/></svg>';
      const highlight = document.createElement("div");
      highlight.id = "recording-target";
      highlight.setAttribute("aria-hidden", "true");
      highlight.style.cssText = "position:fixed;box-sizing:border-box;border:3px solid #fbbf24;border-radius:10px;background:#fbbf2414;box-shadow:0 0 0 2px #17201d80,0 0 20px #fbbf2460;z-index:2147483645;pointer-events:none;opacity:0";
      const pulse = document.createElement("div");
      pulse.id = "recording-click";
      pulse.setAttribute("aria-hidden", "true");
      pulse.style.cssText = "position:fixed;width:26px;height:26px;border:3px solid #fbbf24;background:#fbbf2440;border-radius:50%;z-index:2147483646;pointer-events:none;opacity:0";
      document.body.append(highlight, pulse, cursor);
    });
  });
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
  await click(page, page.getByRole("button", { name: "Add provider", exact: true }));
  await caption(page, "1. Choose the provider preset and confirm its endpoint.");
  await select(page, page.getByLabel("Provider type"), "openai");
  await fill(page, page.getByLabel("Display name"), "OpenAI");
  await expect(page.getByLabel("Base URL")).toHaveValue("https://api.openai.com/v1");
  await caption(page, "2. Enter your provider API key. This recording uses an intentionally fake key.");
  await type(page, page.getByLabel("API key", { exact: true }), "sk_demo_not_a_real_key", 65);
  await caption(page, "3. Load models, then enter or select the default model.");
  await click(page, page.getByRole("button", { name: "Load models" }));
  await expect(page.locator("#provider-models option")).toHaveCount(3);
  await fill(page, page.getByLabel("Default model"), "gpt-5-mini");
  await page.waitForTimeout(1000);
  await click(page, page.getByRole("button", { name: "Save provider" }));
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
  await click(page, page.getByRole("button", { name: "Add application", exact: true }));
  await caption(page, "1. Give this connection a recognizable name.");
  await type(page, page.getByLabel("Application name"), "Example client", 90);
  await caption(page, "2. Follow the default provider, or pin this application to a specific provider.");
  await select(page, page.getByRole("combobox", { name: "Provider", exact: true }), "");
  await caption(page, "3. Choose which models the client may access. Here, allow only the default model.");
  await select(page, page.getByLabel("Model access"), "defaultOnly");
  await click(page, page.getByRole("button", { name: "Create application" }));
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
  await click(page, card.getByRole("button", { name: "Copy", exact: true }).nth(0));
  const baseUrl = await page.evaluate(() => navigator.clipboard.readText());
  expect(baseUrl).toBe("http://localhost:43100/v1");
  await caption(page, "2. Copy the generated application key — not the upstream provider key.");
  await click(page, card.getByRole("button", { name: "Copy", exact: true }).nth(1));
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
