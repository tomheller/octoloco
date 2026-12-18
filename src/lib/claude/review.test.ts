import { beforeEach, describe, expect, it } from "vitest";
import {
  DEFAULT_CONFIG,
  DEFAULT_TEMPLATE,
  claudeLink,
  isClaudeLink,
  formatRepoPrompts,
  loadReviewConfig,
  parseRepoPrompts,
  renderPrompt,
  saveReviewConfig,
} from "./review";

const vars = { url: "https://github.com/acme/api/pull/42", repo: "acme/api", number: 42, title: "Fix it & go" };

describe("claude review link", () => {
  beforeEach(() => localStorage.clear());

  it("builtin mode prompts /code-review with the PR url", () => {
    expect(renderPrompt({ mode: "builtin", template: "ignored" }, vars)).toBe(`/code-review ${vars.url}`);
    expect(DEFAULT_TEMPLATE).toContain("{url}");
  });

  it("custom mode fills every placeholder and leaves unknown ones alone", () => {
    const t = "Review {repo}#{number} \"{title}\" at {url} {other}";
    expect(renderPrompt({ mode: "custom", template: t }, vars)).toBe(
      `Review acme/api#42 "Fix it & go" at ${vars.url} {other}`,
    );
  });

  it("with a checkout the link carries its folder; without one it has none", () => {
    const withFolder = claudeLink("/code-review x", "/home/me/code/acme/api");
    expect(withFolder).toBe("claude://code/new?q=%2Fcode-review%20x&folder=%2Fhome%2Fme%2Fcode%2Facme%2Fapi");
    const without = claudeLink("/code-review x", null);
    expect(without).toBe("claude://code/new?q=%2Fcode-review%20x");
    expect(without).not.toContain("folder");
    expect(claudeLink("p", "  ")).not.toContain("folder");
  });

  it("encodes prompts and folders with spaces, ampersands and unicode", () => {
    const link = claudeLink("a&b=c d", "/tmp/my repo/é");
    const u = new URL(link);
    expect(u.searchParams.get("q")).toBe("a&b=c d");
    expect(u.searchParams.get("folder")).toBe("/tmp/my repo/é");
  });

  it("only claude://code/new links are accepted by the opener check", () => {
    expect(isClaudeLink(claudeLink("p", null))).toBe(true);
    expect(isClaudeLink("https://example.com")).toBe(false);
    expect(isClaudeLink("claude://settings")).toBe(false);
    expect(isClaudeLink("file:///etc/passwd")).toBe(false);
  });

  it("stores and reloads the config; bad stored data falls back to the default", () => {
    expect(loadReviewConfig()).toEqual(DEFAULT_CONFIG);
    saveReviewConfig({ mode: "custom", template: "Use X on {url}" });
    expect(loadReviewConfig()).toEqual({ mode: "custom", template: "Use X on {url}" });
    localStorage.setItem("octoloco.claudeReview", "{nope");
    expect(loadReviewConfig()).toEqual(DEFAULT_CONFIG);
    localStorage.setItem("octoloco.claudeReview", JSON.stringify({ mode: "x", template: "" }));
    expect(loadReviewConfig()).toEqual(DEFAULT_CONFIG);
  });
});

describe("per-repo review prompts", () => {
  const vars = { url: "https://github.com/acme/api/pull/4", repo: "acme/api", number: 4, title: "T" };
  it("a repo's prompt wins over the built-in and custom prompts, other repos keep theirs", () => {
    const config = { mode: "builtin" as const, template: "x {url}", repos: { "acme/api": "Check migrations in {url}" } };
    expect(renderPrompt(config, vars)).toBe("Check migrations in https://github.com/acme/api/pull/4");
    expect(renderPrompt(config, { ...vars, repo: "acme/web" })).toBe("/code-review https://github.com/acme/api/pull/4");
  });
  it("parses owner/name lines and drops the rest", () => {
    expect(parseRepoPrompts("acme/api: Look at {url}\nnonsense\nbad key: x\nacme/web:   ")).toEqual({ "acme/api": "Look at {url}" });
    expect(parseRepoPrompts("")).toBeUndefined();
    expect(formatRepoPrompts({ "acme/api": "Hi" })).toBe("acme/api: Hi");
  });
  it("round-trips through storage", () => {
    saveReviewConfig({ mode: "builtin", template: "x", repos: { "acme/api": "Hi" } });
    expect(loadReviewConfig().repos).toEqual({ "acme/api": "Hi" });
  });
});
