import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { EXAMPLE_AGENT, loadReviewConfig } from "../claude/review";
import ClaudeSettings from "./ClaudeSettings.svelte";

describe("Claude review settings", () => {
  beforeEach(() => localStorage.clear());

  it("previews the built-in /code-review prompt by default", () => {
    render(ClaudeSettings);
    expect(screen.getByTestId("claude-preview").textContent).toBe("/code-review https://github.com/acme/api/pull/42");
    expect(screen.queryByTestId("claude-template")).toBeNull();
  });

  it("switching to a custom prompt stores it and updates the preview", async () => {
    render(ClaudeSettings);
    await fireEvent.click(screen.getByLabelText("Custom prompt"));
    const box = screen.getByTestId("claude-template") as HTMLTextAreaElement;
    await fireEvent.input(box, { target: { value: "Check {repo}#{number} at {url}" } });
    expect(screen.getByTestId("claude-preview").textContent).toBe("Check acme/api#42 at https://github.com/acme/api/pull/42");
    expect(loadReviewConfig()).toEqual({ mode: "custom", template: "Check {repo}#{number} at {url}" });
  });

  it("a per-repo prompt is stored and the preview uses it for that repo", async () => {
    render(ClaudeSettings);
    await fireEvent.input(screen.getByTestId("claude-repos"), { target: { value: "acme/api: Look hard at {url}" } });
    expect(loadReviewConfig().repos).toEqual({ "acme/api": "Look hard at {url}" });
    expect(screen.getByTestId("claude-preview").textContent).toBe("Look hard at https://github.com/acme/api/pull/42");
    await fireEvent.input(screen.getByTestId("claude-repos"), { target: { value: "" } });
    expect(loadReviewConfig().repos).toBeUndefined();
  });

  it("the example button selects custom mode with an agent prompt", async () => {
    render(ClaudeSettings);
    await fireEvent.click(screen.getByTestId("claude-use-example"));
    expect(screen.getByTestId("claude-preview").textContent).toContain("pr-reviewer agent");
    expect(loadReviewConfig().mode).toBe("custom");
  });

  it("copies the example agent file", async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(ClaudeSettings);
    await fireEvent.click(screen.getByTestId("claude-copy-agent"));
    expect(writeText).toHaveBeenCalledWith(EXAMPLE_AGENT);
  });
});
