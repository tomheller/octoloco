import { get } from "svelte/store";
import { describe, expect, it } from "vitest";
import { batchAdvice, clearFailure, cloneFailures, isFailure, recordFailure, sshMightHelp, stopsBatch } from "./failures";

describe("clone failures", () => {
  it("are remembered per repo and cleared on success", () => {
    recordFailure(1, "CloneAuth");
    recordFailure(2, "CloneNetwork");
    expect(get(cloneFailures)).toEqual({ 1: "CloneAuth", 2: "CloneNetwork" });
    clearFailure(1);
    expect(get(cloneFailures)).toEqual({ 2: "CloneNetwork" });
    clearFailure(2);
  });
  it("a cancel is not a failure; auth and disk stop a batch, one bad repo does not", () => {
    expect(isFailure("Cancelled")).toBe(false);
    expect(isFailure("CloneNetwork")).toBe(true);
    expect(stopsBatch("CloneAuth")).toBe(true);
    expect(stopsBatch("CloneDisk")).toBe(true);
    expect(stopsBatch("CloneNotFound")).toBe(false);
    expect(stopsBatch("CloneNetwork")).toBe(false);
  });
  it("SSH is offered for auth and access failures, not for network or disk", () => {
    expect(sshMightHelp("CloneAuth")).toBe(true);
    expect(sshMightHelp("CloneNotFound")).toBe(true);
    expect(sshMightHelp("CloneNetwork")).toBe(false);
    expect(sshMightHelp("CloneDisk")).toBe(false);
    expect(batchAdvice("CloneAuth")).toContain("gh auth setup-git");
  });
});
