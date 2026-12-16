import { describe, expect, it } from "vitest";
import { reportUrl, systemName } from "./report";

describe("reportUrl", () => {
  it("names the bug form and fills the version and system", () => {
    const u = new URL(reportUrl("0.2.0", "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit"));
    expect(u.origin + u.pathname).toBe("https://github.com/tomheller/octoloco/issues/new");
    expect(u.searchParams.get("template")).toBe("bug_report.yml");
    expect(u.searchParams.get("version")).toBe("0.2.0");
    expect(u.searchParams.get("system")).toBe("Linux");
  });

  it("leaves out what it does not know and adds nothing else", () => {
    const u = new URL(reportUrl("", "something odd"));
    expect([...u.searchParams.keys()]).toEqual(["template"]);
  });

  it("recognises the three desktop systems", () => {
    expect(systemName("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toBe("Windows");
    expect(systemName("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)")).toBe("macOS");
    expect(systemName("Mozilla/5.0 (X11; Linux x86_64)")).toBe("Linux");
  });
});
