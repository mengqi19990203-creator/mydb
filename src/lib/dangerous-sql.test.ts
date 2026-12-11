import { describe, expect, it } from "vitest";
import { findDangerousSql } from "./dangerous-sql";

describe("findDangerousSql", () => {
  it("returns null for safe statements", () => {
    expect(findDangerousSql("SELECT * FROM orders")).toBeNull();
    expect(findDangerousSql("UPDATE orders SET note = 'x' WHERE id = 1")).toBeNull();
    expect(
      findDangerousSql("SELECT * FROM orders WHERE note = 'DROP TABLE orders'"),
    ).toBeNull();
    expect(findDangerousSql("-- DROP TABLE orders\nSELECT 1")).toBeNull();
  });

  it("flags UPDATE and DELETE without a WHERE clause", () => {
    const update = findDangerousSql("UPDATE orders SET paid = 1");
    expect(update?.kind).toBe("missing-where");
    expect(update?.highRisk).toBe(true);

    const deleteAll = findDangerousSql("DELETE FROM orders");
    expect(deleteAll?.kind).toBe("missing-where");

    const statement = findDangerousSql("SELECT 1; DELETE FROM orders");
    expect(statement?.kind).toBe("missing-where");
    expect(statement?.statement).toBe("DELETE FROM orders");
  });

  it("flags DROP, TRUNCATE and ALTER TABLE ... DROP", () => {
    expect(findDangerousSql("DROP TABLE orders")?.kind).toBe("drop");
    expect(findDangerousSql("TRUNCATE TABLE orders")?.kind).toBe("truncate");
    expect(findDangerousSql("ALTER TABLE orders DROP COLUMN note")?.kind).toBe(
      "drop-column",
    );
  });
});
