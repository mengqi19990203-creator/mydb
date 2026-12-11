import { describe, expect, it } from "vitest";
import {
  hasSqlContent,
  splitSqlStatements,
  statementAtCursor,
  statementRangeAtCursor,
} from "./sql-statements";

describe("splitSqlStatements", () => {
  it("splits statements and trims surrounding whitespace", () => {
    const ranges = splitSqlStatements("SELECT 1; SELECT 2;");
    expect(ranges.map((range) => range.text)).toEqual([
      "SELECT 1",
      "SELECT 2",
    ]);
  });

  it("keeps semicolons inside quoted text and dollar-quoted bodies", () => {
    const quoted = splitSqlStatements("SELECT ';' AS semi; SELECT 2");
    expect(quoted).toHaveLength(2);
    expect(quoted[1].text).toBe("SELECT 2");

    const dollar = splitSqlStatements(
      "CREATE FUNCTION f() RETURNS int AS $$ BEGIN; RETURN 1; END; $$ LANGUAGE plpgsql;\nSELECT 1",
    );
    expect(dollar).toHaveLength(2);
    expect(dollar[0].text).toContain("BEGIN; RETURN 1; END;");
    expect(dollar[1].text).toBe("SELECT 1");
  });

  it("ignores semicolons inside comments", () => {
    const ranges = splitSqlStatements("-- a; b\nSELECT 1; /* c; d */ SELECT 2");
    expect(ranges).toHaveLength(2);
    expect(ranges[1].text).toBe("/* c; d */ SELECT 2");
  });

  it("returns an empty list for blank SQL", () => {
    expect(splitSqlStatements("  ; ;\n")).toEqual([]);
  });
});

describe("hasSqlContent", () => {
  it("ignores whitespace and comments", () => {
    expect(hasSqlContent(" -- comment\n /* block */ ")).toBe(false);
    expect(hasSqlContent("SELECT 1")).toBe(true);
  });
});

describe("statement helpers", () => {
  const sql = "SELECT 1;\nSELECT 2;\nSELECT 3";

  it("finds the statement under the cursor", () => {
    expect(statementAtCursor(sql, 2)).toBe("SELECT 1");
    expect(statementAtCursor(sql, 12)).toBe("SELECT 2");
    expect(statementAtCursor(sql, 22)).toBe("SELECT 3");
  });

  it("returns null when there is no statement", () => {
    expect(statementRangeAtCursor("", 0)).toBeNull();
    expect(statementAtCursor("", 0)).toBe("");
  });
});
