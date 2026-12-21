import { act, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import ApplicationStatsPage from "./ApplicationStatsPage";
import type { ApplicationStats } from "./types";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const usage = { requests: 4, tokensIn: 100, tokensOut: 50, totalTokens: 150, averageTokens: 37.5, averageTokensPerSecond: 12.5 };
const stats: ApplicationStats = {
  applicationId: "a1", applicationName: "OpenCode", historical: usage,
  providers: [{ providerId: "p1", providerName: "OpenAI", ...usage }, { providerId: null, providerName: "Unavailable", ...usage }],
  daily: [{ date: "2026-12-21", ...usage }], monthly: [{ date: "2026-12", ...usage }],
};
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

describe("application statistics", () => {
  beforeEach(() => {
    invoke.mockReset().mockImplementation((command: string) => Promise.resolve(command === "application_stats" ? stats : []));
    vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  });

  it("shows overall usage, charts, and every used provider", async () => {
    render(<MemoryRouter initialEntries={["/applications/a1/stats"]}><App/></MemoryRouter>);
    expect(screen.getByRole("status")).toHaveTextContent("Loading statistics");
    expect(await screen.findByText("OpenCode statistics")).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Overall usage" })).getByText("150")).toBeInTheDocument();
    const providers = screen.getByRole("region", { name: "Usage by provider" });
    expect(within(providers).getByText("OpenAI")).toBeInTheDocument();
    expect(within(providers).getByText("Unavailable")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Daily token consumption" })).toBeInTheDocument();
    expect(screen.getAllByRole("link", { name: "Applications" })).toHaveLength(2);
    expect(invoke).toHaveBeenCalledWith("application_stats", { id: "a1" });
  });

  it("shows load errors", async () => {
    invoke.mockRejectedValueOnce(new Error("Application not found"));
    render(<MemoryRouter initialEntries={["/applications/missing/stats"]}><App/></MemoryRouter>);
    expect(await screen.findByRole("alert")).toHaveTextContent("Application not found");
  });

  it("shows an empty provider state", async () => {
    invoke.mockResolvedValueOnce({ ...stats, providers: [] });
    render(<MemoryRouter initialEntries={["/applications/a1/stats"]}><App/></MemoryRouter>);
    expect(await screen.findByText("No provider usage yet")).toBeInTheDocument();
  });

  it("handles a missing route parameter and ignores stale results", async () => {
    render(<MemoryRouter><Routes><Route path="/" element={<ApplicationStatsPage/>}/></Routes></MemoryRouter>);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("application_stats", { id: "" }));
    const pending = deferred<ApplicationStats>();
    invoke.mockReturnValueOnce(pending.promise);
    const view = render(<MemoryRouter initialEntries={["/applications/a1/stats"]}><App/></MemoryRouter>);
    view.unmount();
    await act(async () => pending.resolve(stats));
    const failure = deferred<ApplicationStats>();
    invoke.mockReturnValueOnce(failure.promise);
    const next = render(<MemoryRouter initialEntries={["/applications/a1/stats"]}><App/></MemoryRouter>);
    next.unmount();
    await act(async () => failure.reject(new Error("stale")));
  });
});
