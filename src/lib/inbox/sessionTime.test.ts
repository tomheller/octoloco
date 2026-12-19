// U50: the timer's display helpers.
import { describe, expect, it } from "vitest";
import { budgetShare, fmtClock, fmtSpent } from "./sessionTime";

describe("fmtClock", () => {
  it("shows minutes and seconds, and hours past an hour", () => {
    expect(fmtClock(0)).toBe("0:00");
    expect(fmtClock(425)).toBe("7:05");
    expect(fmtClock(3599)).toBe("59:59");
    expect(fmtClock(3723)).toBe("1:02:03");
  });
  it("is 0:00 for negative or non-finite input", () => {
    for (const v of [-5, Number.NaN, Number.POSITIVE_INFINITY]) expect(fmtClock(v)).toBe("0:00");
  });
});

describe("fmtSpent", () => {
  it("rounds to whole minutes", () => {
    expect(fmtSpent(20)).toBe("<1 min");
    expect(fmtSpent(30)).toBe("1 min");
    expect(fmtSpent(425)).toBe("7 min");
    expect(fmtSpent(3600)).toBe("1 h");
    expect(fmtSpent(3900)).toBe("1 h 5 min");
    expect(fmtSpent(-1)).toBe("<1 min");
  });
});

describe("budgetShare", () => {
  it("is the fraction of the budget used, capped at 1", () => {
    expect(budgetShare(450, 30)).toBe(0.25);
    expect(budgetShare(99_999, 30)).toBe(1);
  });
  it("is 0 with no budget or no time", () => {
    expect(budgetShare(100, 0)).toBe(0);
    expect(budgetShare(0, 30)).toBe(0);
    expect(budgetShare(Number.NaN, 30)).toBe(0);
  });
});
