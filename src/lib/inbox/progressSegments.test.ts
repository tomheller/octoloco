// The daily progress bar: one segment per PR, the cleared ones filled.
import { describe, expect, it } from "vitest";
import { MAX_SEGMENTS, progressSegments } from "./viewModel";

describe("progressSegments", () => {
  it("is one segment per PR with the first cleared ones filled", () => {
    expect(progressSegments(3, 11)).toEqual([...Array(3).fill(true), ...Array(8).fill(false)]);
    expect(progressSegments(0, 2)).toEqual([false, false]);
    expect(progressSegments(2, 2)).toEqual([true, true]);
  });

  it("is empty when nothing was asked, and clamps odd counts", () => {
    expect(progressSegments(0, 0)).toEqual([]);
    expect(progressSegments(5, 3)).toEqual([true, true, true]);
    expect(progressSegments(-2, 3)).toEqual([false, false, false]);
  });

  it("scales a large day down but never shows none done as some, or part done as all", () => {
    const big = progressSegments(1, 200);
    expect(big).toHaveLength(MAX_SEGMENTS);
    expect(big.filter(Boolean)).toHaveLength(1);
    const almost = progressSegments(199, 200);
    expect(almost.filter(Boolean)).toHaveLength(MAX_SEGMENTS - 1);
    expect(progressSegments(0, 200).some(Boolean)).toBe(false);
    expect(progressSegments(200, 200).every(Boolean)).toBe(true);
  });
});
