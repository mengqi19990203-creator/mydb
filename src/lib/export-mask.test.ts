import { describe, expect, it } from "vitest";
import {
  maskExportRows,
  maskExportValue,
  maskRuleIssue,
  normalizeMaskRule,
  pruneMaskRules,
  type ExportMaskRule,
} from "./export-mask";

function rule(overrides: Partial<ExportMaskRule>): ExportMaskRule {
  return { column: "value", kind: "full", ...overrides };
}

describe("maskExportValue", () => {
  it("masks whole values without leaking the length", () => {
    expect(maskExportValue("secret", rule({ kind: "full" }))).toBe("***");
    expect(maskExportValue("", rule({ kind: "full" }))).toBe("");
    expect(maskExportValue(null, rule({ kind: "full" }))).toBeNull();
    expect(maskExportValue(undefined, rule({ kind: "full" }))).toBeUndefined();
  });

  it("keeps the requested number of leading and trailing characters", () => {
    expect(
      maskExportValue(
        "13800138000",
        rule({ kind: "keep", keepStart: 3, keepEnd: 4 }),
      ),
    ).toBe("138****8000");
    expect(
      maskExportValue("abc", rule({ kind: "keep", keepStart: 2, keepEnd: 2 })),
    ).toBe("***");
    expect(
      maskExportValue("秘密值", rule({ kind: "keep", keepStart: 1, keepEnd: 0 })),
    ).toBe("秘***");
  });

  it("handles email, phone, id card, bank card and names", () => {
    expect(maskExportValue("alice@example.com", rule({ kind: "email" }))).toBe(
      "a***@example.com",
    );
    expect(maskExportValue("not-an-email", rule({ kind: "email" }))).toBe(
      "************",
    );
    expect(maskExportValue("13800138000", rule({ kind: "phone" }))).toBe(
      "138****8000",
    );
    expect(maskExportValue("110101199001011234", rule({ kind: "idCard" }))).toBe(
      "110********1234",
    );
    expect(
      maskExportValue("6222 0202 0000 1234", rule({ kind: "bankCard" })),
    ).toBe("**** **** **** 1234");
    expect(maskExportValue("张三", rule({ kind: "name" }))).toBe("张***");
    expect(maskExportValue("A", rule({ kind: "name" }))).toBe("***");
  });

  it("applies custom regular expressions and falls back on bad patterns", () => {
    expect(
      maskExportValue(
        "key=abc123",
        rule({ kind: "custom", pattern: "[a-z0-9]{3}$", replacement: "***" }),
      ),
    ).toBe("key=abc***");
    expect(
      maskExportValue(
        "abc",
        rule({ kind: "custom", pattern: "(", replacement: "***" }),
      ),
    ).toBe("***");
  });

  it("converts non-string values only when a rule applies", () => {
    expect(maskExportValue(42, rule({ kind: "full" }))).toBe("***");
    expect(maskExportValue(42, undefined)).toBe(42);
    expect(
      maskExportValue({ a: 1 }, rule({ kind: "full" })),
    ).toBe("***");
  });
});

describe("rule validation", () => {
  it("rejects unknown kinds, empty columns and invalid regexes", () => {
    expect(normalizeMaskRule({ column: "a", kind: "nope" })).toBeNull();
    expect(normalizeMaskRule({ column: " ", kind: "full" })).toBeNull();
    expect(
      normalizeMaskRule({ column: "a", kind: "custom", pattern: "(" }),
    ).toBeNull();
  });

  it("drops rules for missing columns and de-duplicates by column", () => {
    const rules = pruneMaskRules(["a", "b"], [
      { column: "a", kind: "full" },
      { column: "missing", kind: "full" },
      { column: "a", kind: "email" },
      { column: "b", kind: "phone" },
    ]);
    expect(rules).toEqual([
      { column: "a", kind: "email" },
      { column: "b", kind: "phone" },
    ]);
  });
});

describe("maskRuleIssue", () => {
  it("blocks exports whose custom regex would be dropped", () => {
    expect(
      maskRuleIssue(["a"], [rule({ column: "a", kind: "custom", pattern: "(" })]),
    ).toContain("正则无效");
    expect(
      maskRuleIssue(["a"], [rule({ column: "a", kind: "custom", pattern: "" })]),
    ).toContain("不能为空");
  });

  it("ignores rules for columns outside the export", () => {
    expect(
      maskRuleIssue(
        ["a"],
        [rule({ column: "missing", kind: "custom", pattern: "(" })],
      ),
    ).toBe("");
    expect(maskRuleIssue(["a"], [rule({ column: "a", kind: "phone" })])).toBe(
      "",
    );
  });
});

describe("maskExportRows", () => {
  it("masks only configured columns and preserves NULL", () => {
    const rows = maskExportRows(
      ["id", "email", "note"],
      [
        [1, "alice@example.com", null],
        [2, "bob@example.com", "plain"],
      ],
      [
        { column: "email", kind: "email" },
        { column: "note", kind: "full" },
      ],
    );
    expect(rows).toEqual([
      [1, "a***@example.com", null],
      [2, "b***@example.com", "***"],
    ]);
  });

  it("returns rows unchanged when no rule matches", () => {
    const rows = [[1, "x"]];
    expect(maskExportRows(["a"], rows, [])).toBe(rows);
    expect(
      maskExportRows(["a"], rows, [{ column: "missing", kind: "full" }]),
    ).toBe(rows);
  });
});
