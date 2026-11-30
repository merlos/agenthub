import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const read = (path: string) => readFileSync(resolve(process.cwd(), path), "utf8");

describe("frontend CI prerequisites", () => {
  it.each([
    [".github/workflows/quality.yml", "frontend"],
    [".github/workflows/release.yml", "validate"],
  ])("installs both dependency sets before testing in %s", (path, job) => {
    const workflow = read(path);
    const steps = workflow.split(`  ${job}:\n`)[1].split(/\n  \w+:\n/)[0];
    expect(steps).toContain("node-version: 22");
    expect(steps).toContain("package-lock.json\n            website/package-lock.json");
    const rootInstall = steps.indexOf("- run: npm ci\n");
    const websiteInstall = steps.indexOf("- run: npm ci --prefix website\n");
    const test = steps.indexOf("- run: npm test\n");
    expect(rootInstall).toBeGreaterThanOrEqual(0);
    expect(websiteInstall).toBeGreaterThan(rootInstall);
    expect(test).toBeGreaterThan(websiteInstall);
  });

  it("records the supported Node versions consistently in the manifest and lockfile", () => {
    const manifest = JSON.parse(read("package.json"));
    const lock = JSON.parse(read("package-lock.json"));
    expect(manifest.engines.node).toBe("^22.12.0 || ^24.0.0 || >=26.0.0");
    expect(lock.packages[""].engines).toEqual(manifest.engines);
  });
});
