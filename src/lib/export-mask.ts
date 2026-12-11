/**
 * Column masking applied while exporting or copying data. Rules are stored per
 * connection and table (or `__query__` for query results) and only affect the
 * produced file; the grid, database and execution history keep raw values.
 */

export type ExportMaskKind =
  | "full"
  | "keep"
  | "email"
  | "phone"
  | "idCard"
  | "bankCard"
  | "name"
  | "custom";

export interface ExportMaskRule {
  column: string;
  kind: ExportMaskKind;
  /** Characters kept at the start for `keep` (0-64). */
  keepStart?: number;
  /** Characters kept at the end for `keep` (0-64). */
  keepEnd?: number;
  /** Mask character for `keep` / `name`; `*` by default. */
  maskChar?: "*" | "•";
  /** JavaScript / Rust regular expression for `custom`. */
  pattern?: string;
  /** Replacement text for `custom`, `***` by default. */
  replacement?: string;
}

export interface ExportMaskState {
  enabled: boolean;
  rules: ExportMaskRule[];
}

export const EXPORT_MASK_KINDS: readonly ExportMaskKind[] = [
  "full",
  "keep",
  "email",
  "phone",
  "idCard",
  "bankCard",
  "name",
  "custom",
];

export const EXPORT_MASK_LABELS: Record<ExportMaskKind, string> = {
  full: "全部掩码",
  keep: "保留首尾",
  email: "邮箱",
  phone: "手机号",
  idCard: "身份证",
  bankCard: "银行卡",
  name: "姓名",
  custom: "自定义正则",
};

const STORAGE_KEY = "mydb.exportMasks.v1";
const MAX_SCOPES = 200;
const MAX_STARS = 32;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function clampInt(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(64, Math.floor(value)));
}

export function isExportMaskKind(value: unknown): value is ExportMaskKind {
  return (
    typeof value === "string" &&
    (EXPORT_MASK_KINDS as readonly string[]).includes(value)
  );
}

export function normalizeMaskRule(input: unknown): ExportMaskRule | null {
  if (!isRecord(input)) return null;
  const column = typeof input.column === "string" ? input.column.trim() : "";
  if (!column || !isExportMaskKind(input.kind)) return null;
  const rule: ExportMaskRule = { column, kind: input.kind };
  if (rule.kind === "keep") {
    rule.keepStart = clampInt(Number(input.keepStart ?? 0));
    rule.keepEnd = clampInt(Number(input.keepEnd ?? 4));
    rule.maskChar = input.maskChar === "•" ? "•" : "*";
  } else if (rule.kind === "custom") {
    const pattern = typeof input.pattern === "string" ? input.pattern : "";
    if (!pattern) return null;
    try {
      new RegExp(pattern);
    } catch {
      return null;
    }
    rule.pattern = pattern;
    rule.replacement =
      typeof input.replacement === "string" ? input.replacement : "***";
  }
  return rule;
}

/** Drops rules for missing columns, invalid regexes and duplicates. */
export function pruneMaskRules(
  columns: readonly string[],
  rules: readonly unknown[],
): ExportMaskRule[] {
  const known = new Set(columns);
  const kept = new Map<string, ExportMaskRule>();
  for (const input of rules) {
    const rule = normalizeMaskRule(input);
    if (!rule || !known.has(rule.column)) continue;
    kept.set(rule.column, rule);
  }
  return [...kept.values()];
}

export function hasMaskRules(rules: readonly ExportMaskRule[]): boolean {
  return rules.length > 0;
}

function displayText(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "object") {
    try {
      return JSON.stringify(value);
    } catch {
      return String(value);
    }
  }
  return String(value);
}

function stars(count: number, rule: ExportMaskRule): string {
  const char = rule.maskChar === "•" ? "•" : "*";
  return char.repeat(Math.min(Math.max(count, 3), MAX_STARS));
}

function maskText(text: string, rule: ExportMaskRule): string {
  if (!text) return text;
  const chars = [...text];
  switch (rule.kind) {
    case "full":
      return "***";
    case "keep": {
      const start = clampInt(rule.keepStart ?? 0);
      const end = clampInt(rule.keepEnd ?? 0);
      if (chars.length <= start + end) return stars(chars.length, rule);
      return (
        chars.slice(0, start).join("") +
        stars(chars.length - start - end, rule) +
        (end ? chars.slice(-end).join("") : "")
      );
    }
    case "email": {
      const at = text.lastIndexOf("@");
      if (at <= 0) return stars(chars.length, rule);
      return `${chars[0]}***${text.slice(at)}`;
    }
    case "phone":
      return chars.length >= 7
        ? `${chars.slice(0, 3).join("")}****${chars.slice(-4).join("")}`
        : stars(chars.length, rule);
    case "idCard":
      return chars.length >= 8
        ? `${chars.slice(0, 3).join("")}********${chars.slice(-4).join("")}`
        : stars(chars.length, rule);
    case "bankCard": {
      let digitsLeft = 4;
      let sawDigit = false;
      const masked = [...chars];
      for (let index = masked.length - 1; index >= 0; index -= 1) {
        if (!/\d/.test(masked[index])) continue;
        sawDigit = true;
        if (digitsLeft > 0) {
          digitsLeft -= 1;
        } else {
          masked[index] = rule.maskChar === "•" ? "•" : "*";
        }
      }
      return sawDigit ? masked.join("") : stars(chars.length, rule);
    }
    case "name":
      return chars.length <= 1
        ? "***"
        : `${chars[0]}${stars(chars.length - 1, rule)}`;
    case "custom": {
      try {
        return text.replace(
          new RegExp(rule.pattern ?? "", "g"),
          rule.replacement ?? "***",
        );
      } catch {
        return stars(chars.length, rule);
      }
    }
    default:
      return text;
  }
}

/**
 * Masks one value. NULL stays NULL, empty strings stay empty, and non-string
 * values become strings because a masked number cannot remain numeric.
 */
export function maskExportValue(
  value: unknown,
  rule: ExportMaskRule | undefined,
): unknown {
  if (!rule || value === null || value === undefined) return value;
  const text = displayText(value);
  if (!text) return value;
  return maskText(text, rule);
}

/** Applies the configured column rules to every row; other columns untouched. */
export function maskExportRows(
  columns: readonly string[],
  rows: readonly (readonly unknown[])[],
  rules: readonly ExportMaskRule[],
): unknown[][] {
  const active = pruneMaskRules(columns, rules);
  if (!active.length) return rows as unknown[][];
  const byIndex = new Map<number, ExportMaskRule>();
  for (const rule of active) {
    const index = columns.indexOf(rule.column);
    if (index >= 0) byIndex.set(index, rule);
  }
  return rows.map((row) =>
    row.map((value, index) => {
      const rule = byIndex.get(index);
      return rule ? maskExportValue(value, rule) : value;
    }),
  );
}

export function maskScopeKey(
  connectionId: string,
  table: string | null,
): string {
  return `${connectionId}::${table ?? "__query__"}`;
}

type MaskStore = Record<string, unknown>;

function readStore(): MaskStore {
  if (typeof localStorage === "undefined") return {};
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    return isRecord(parsed) ? parsed : {};
  } catch {
    return {};
  }
}

/** Reads saved rules without checking them against a table's current columns. */
export function loadStoredExportMask(
  connectionId: string,
  table: string | null,
): ExportMaskState {
  const entry = readStore()[maskScopeKey(connectionId, table)];
  if (!isRecord(entry)) return { enabled: false, rules: [] };
  const kept = new Map<string, ExportMaskRule>();
  const inputs = Array.isArray(entry.rules) ? entry.rules : [];
  for (const input of inputs) {
    const rule = normalizeMaskRule(input);
    if (rule) kept.set(rule.column, rule);
  }
  const rules = [...kept.values()];
  return {
    enabled: entry.enabled === true && rules.length > 0,
    rules,
  };
}

export function loadExportMask(
  connectionId: string,
  table: string | null,
  columns: readonly string[],
): ExportMaskState {
  const stored = loadStoredExportMask(connectionId, table);
  const rules = pruneMaskRules(columns, stored.rules);
  return {
    enabled: stored.enabled && rules.length > 0,
    rules,
  };
}

/**
 * Returns a human-readable issue for rules that would otherwise be silently
 * dropped while exporting (which would leak the raw value). Empty means valid.
 */
export function maskRuleIssue(
  columns: readonly string[],
  rules: readonly ExportMaskRule[],
): string {
  const known = new Set(columns);
  for (const rule of rules) {
    if (!known.has(rule.column)) continue;
    if (!isExportMaskKind(rule.kind)) {
      return `列「${rule.column}」的脱敏规则类型无效`;
    }
    if (rule.kind !== "custom") continue;
    if (!rule.pattern) {
      return `列「${rule.column}」的自定义脱敏正则不能为空`;
    }
    try {
      new RegExp(rule.pattern);
    } catch {
      return `列「${rule.column}」的自定义脱敏正则无效`;
    }
  }
  return "";
}

export function saveExportMask(
  connectionId: string,
  table: string | null,
  columns: readonly string[],
  state: ExportMaskState,
): void {
  if (typeof localStorage === "undefined") return;
  const rules = pruneMaskRules(columns, state.rules);
  const entry = {
    enabled: state.enabled && rules.length > 0,
    rules,
  };
  const key = maskScopeKey(connectionId, table);
  const store = readStore();
  delete store[key];
  store[key] = entry;
  const keys = Object.keys(store);
  if (keys.length > MAX_SCOPES) {
    for (const stale of keys.slice(0, keys.length - MAX_SCOPES)) {
      delete store[stale];
    }
  }
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(store));
  } catch {
    // Quota / private mode: masking still works for this export.
  }
}
