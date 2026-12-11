import { describe, expect, it } from "vitest";
import { guardFormulaText } from "./csv-safety";

describe("guardFormulaText", () => {
  it("prefixes spreadsheet formulas with an apostrophe", () => {
    expect(guardFormulaText("=SUM(A1)", "=SUM(A1)", true)).toBe(
      "'=SUM(A1)",
    );
    const payload = "+cmd|' /C calc'!A0";
    expect(guardFormulaText(payload, payload, true)).toBe(`'${payload}`);
    expect(guardFormulaText("@import", "@import", true)).toBe("'@import");
    expect(guardFormulaText("\t=1+1", "\t=1+1", true)).toBe("'\t=1+1");
  });

  it("leaves numbers, normal text and non-string values untouched", () => {
    expect(guardFormulaText("-5", "-5", true)).toBe("-5");
    expect(guardFormulaText("+8613800138000", "+8613800138000", true)).toBe(
      "+8613800138000",
    );
    expect(guardFormulaText("1.5", "1.5", true)).toBe("1.5");
    expect(guardFormulaText("hello", "hello", true)).toBe("hello");
    expect(guardFormulaText("=1", 1, true)).toBe("=1");
    expect(guardFormulaText("=1", null, true)).toBe("=1");
  });

  it("does nothing when the guard is disabled", () => {
    expect(guardFormulaText("=SUM(A1)", "=SUM(A1)", false)).toBe("=SUM(A1)");
  });
});
