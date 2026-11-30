import {
  PROFILE_TYPE_LABELS,
  profileResult,
  type ProfileDataInput,
} from "./result-profile";

/// How many rows the AI may see when the user explicitly enables samples.
export const AI_SAMPLE_ROW_LIMIT = 20;
/// Per-cell character cap so one long value cannot crowd out the rest.
export const AI_SAMPLE_VALUE_LIMIT = 200;
/// Column cap for the aggregate summary sent to the model.
export const AI_SUMMARY_COLUMN_LIMIT = 40;

const EMAIL_PATTERN = /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g;
const CN_MOBILE_PATTERN = /(?<!\d)1[3-9]\d{9}(?!\d)/g;
/// National IDs, long order numbers and similar identifiers. Eleven-digit
/// values are already covered by the mobile pattern, so start at 15 digits
/// to avoid masking ordinary timestamps.
const LONG_ID_PATTERN = /(?<!\d)\d{15,}(?!\d)/g;

export interface RedactedValue {
  text: string;
  masked: boolean;
}

/** Masks common identifiers without pretending to be a security boundary. */
export function redactAiValue(value: unknown): RedactedValue {
  if (value === null || value === undefined) {
    return { text: "NULL", masked: false };
  }
  let text: string;
  if (typeof value === "object") {
    try {
      text = JSON.stringify(value) ?? String(value);
    } catch {
      text = String(value);
    }
  } else {
    text = String(value);
  }
  const before = text;
  text = text
    .replace(EMAIL_PATTERN, "[email]")
    .replace(CN_MOBILE_PATTERN, "[phone]")
    .replace(LONG_ID_PATTERN, "[id]");
  const masked = text !== before;
  text = text.replace(/[\t\r\n]+/g, " ");
  if (text.length > AI_SAMPLE_VALUE_LIMIT) {
    text = `${text.slice(0, AI_SAMPLE_VALUE_LIMIT)}…`;
  }
  return { text, masked };
}

export interface AiSampleInput {
  columns: string[];
  visibleColumns: Array<{ name: string; index: number }>;
  rows: unknown[][];
  limit?: number;
}

export interface AiSampleRows {
  text: string;
  rowCount: number;
  maskedCount: number;
  columnCount: number;
}

/**
 * Builds a tab-separated sample of the currently filtered / sorted result.
 * Only visible columns are included. Values are masked and truncated; the
 * sample is opt-in on the AI dialog and never persisted.
 */
export function buildAiSampleRows(input: AiSampleInput): AiSampleRows {
  const visible = input.visibleColumns.filter(
    (column) => input.columns[column.index] !== undefined,
  );
  const limit = Math.max(1, Math.min(input.limit ?? AI_SAMPLE_ROW_LIMIT, 200));
  const rows = input.rows.slice(0, limit);
  if (!visible.length || !rows.length) {
    return { text: "", rowCount: 0, maskedCount: 0, columnCount: 0 };
  }
  let maskedCount = 0;
  const escape = (text: string) => text.replace(/[\\|]/g, " ");
  const header = visible.map((column) => escape(column.name)).join("\t");
  const lines = rows.map((row) =>
    visible
      .map((column) => {
        const value = redactAiValue(row[column.index]);
        if (value.masked) maskedCount += 1;
        return value.text;
      })
      .join("\t"),
  );
  return {
    text: [header, ...lines].join("\n"),
    rowCount: rows.length,
    maskedCount,
    columnCount: visible.length,
  };
}

export interface AiResultSummaryInput extends ProfileDataInput {
  maxColumns?: number;
}

/**
 * Builds the aggregate-only result context sent by default. It mirrors the
 * visible profile panel: current filter / sort / visible columns, no rows.
 * Top values are masked with the same rules as sample rows.
 */
export function buildAiResultSummary(input: AiResultSummaryInput): string {
  if (!input.columns.length || !input.visibleColumns.length || !input.rows.length) {
    return "";
  }
  const profile = profileResult({
    columns: input.columns,
    visibleColumns: input.visibleColumns,
    rows: input.rows,
    truncated: input.truncated,
    filterSummary: input.filterSummary,
    sourceLabel: input.sourceLabel,
  });
  const maxColumns = Math.max(
    1,
    input.maxColumns ?? AI_SUMMARY_COLUMN_LIMIT,
  );
  const columns = profile.columns.slice(0, maxColumns);
  const lines = columns.map((column) => {
    const parts = [
      `类型 ${PROFILE_TYPE_LABELS[column.type] ?? column.type}`,
      `样本行 ${column.total}`,
      `NULL ${column.nulls}`,
      `空串 ${column.blanks}`,
      `Distinct ${column.distinct}`,
    ];
    if (column.min !== null) parts.push(`最小 ${column.min}`);
    if (column.max !== null) parts.push(`最大 ${column.max}`);
    if (column.average !== null) {
      parts.push(`平均 ${Number(column.average.toFixed(4))}`);
    }
    if (column.dateMin) parts.push(`最早 ${column.dateMin}`);
    if (column.dateMax) parts.push(`最晚 ${column.dateMax}`);
    if (column.quality.length) {
      parts.push(`质量 ${column.quality.join("/")}`);
    }
    if (column.top.length) {
      const top = column.top
        .slice(0, 3)
        .map((value) => `${redactAiValue(value.label).text}(${value.count})`)
        .join(" / ");
      parts.push(`Top ${top}`);
    }
    return `${column.name}: ${parts.join(", ")}`;
  });
  const omitted =
    profile.columns.length > columns.length
      ? `（仅列出前 ${columns.length} / ${profile.columns.length} 列）`
      : "";
  return [
    `${input.sourceLabel ?? "当前显示结果"}：${input.rows.length} 行 × ${input.visibleColumns.length} 列${
      input.truncated ? "（已截断）" : ""
    }`,
    "口径：当前筛选 / 排序 / 可见列；以下为列统计与已脱敏 Top 值，不包含数据行：",
    ...lines,
    omitted,
  ]
    .filter(Boolean)
    .join("\n");
}
