import type { Driver } from "./types";
import { flavorOption } from "./flavors";

/**
 * Compact engine name for badges and selects. Protocol-compatible vendors
 * show their prose name (OceanBase, KingbaseES, …) instead of the driver.
 */
export function driverLabel(driver: Driver | string, flavor?: string): string {
  if (!flavor) return driver;
  return flavorOption(flavor)?.label ?? flavor;
}

/** Capitalised engine name for prose (dialog headers, hints). */
export function engineLabel(driver: Driver | string, flavor?: string): string {
  const option = flavorOption(flavor);
  if (option && option.driver === driver) return option.label;
  if (driver === "mysql") return "MySQL / MariaDB";
  if (driver === "postgres") return "PostgreSQL";
  if (driver === "sqlite") return "SQLite";
  if (driver === "mongodb") return "MongoDB";
  if (driver === "redis") return "Redis";
  return driver;
}
