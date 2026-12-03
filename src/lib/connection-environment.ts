import type { ConnectionConfig } from "./types";

export function environmentLabel(environment: string | undefined): string {
  switch (environment) {
    case "production":
      return "生产";
    case "staging":
      return "预发";
    case "development":
      return "开发";
    default:
      return "未标记";
  }
}

export function isProductionConnection(
  connection: Pick<ConnectionConfig, "environment"> | null | undefined,
): boolean {
  return connection?.environment === "production";
}
