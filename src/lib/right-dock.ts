export type RightDockTab = "history" | "info" | "object" | "sessions";

export interface RightDockTabOption {
  id: RightDockTab;
  label: string;
  icon: "history" | "database" | "table" | "list";
}

export const RIGHT_DOCK_TABS: RightDockTabOption[] = [
  { id: "history", label: "历史", icon: "history" },
  { id: "info", label: "信息", icon: "database" },
  { id: "object", label: "对象", icon: "table" },
  { id: "sessions", label: "会话", icon: "list" },
];

export const RIGHT_DOCK_STORAGE_KEY = "mydb.rightDock.v1";

export interface DockObject {
  connectionId: string;
  kind: string;
  name: string;
  scope: string;
}

const VALID_TABS = new Set<RightDockTab>(
  RIGHT_DOCK_TABS.map((item) => item.id),
);

export function normalizeRightDockTab(value: unknown): RightDockTab {
  return typeof value === "string" && VALID_TABS.has(value as RightDockTab)
    ? (value as RightDockTab)
    : "history";
}

export function loadRightDockTab(): RightDockTab {
  try {
    const raw = window.localStorage.getItem(RIGHT_DOCK_STORAGE_KEY);
    if (!raw) return "history";
    const parsed = JSON.parse(raw) as { version?: number; tab?: unknown };
    if (parsed?.version !== 1) return "history";
    return normalizeRightDockTab(parsed.tab);
  } catch {
    return "history";
  }
}

export function saveRightDockTab(tab: RightDockTab): void {
  try {
    window.localStorage.setItem(
      RIGHT_DOCK_STORAGE_KEY,
      JSON.stringify({ version: 1, tab: normalizeRightDockTab(tab) }),
    );
  } catch {
    // Persisting the dock tab is best-effort.
  }
}
