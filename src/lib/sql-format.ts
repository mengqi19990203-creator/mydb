export type SqlFormatCase = "upper" | "lower" | "preserve";
export type SqlFormatIndentStyle =
  | "standard"
  | "tabularLeft"
  | "tabularRight";
export type SqlFormatLogicalNewline = "before" | "after";
export type SqlFormatDialect = "mysql" | "postgresql" | "sqlite" | "sql";

export interface SqlFormatOptions {
  keywordCase: SqlFormatCase;
  identifierCase: SqlFormatCase;
  dataTypeCase: SqlFormatCase;
  functionCase: SqlFormatCase;
  tabWidth: number;
  useTabs: boolean;
  indentStyle: SqlFormatIndentStyle;
  logicalOperatorNewline: SqlFormatLogicalNewline;
  expressionWidth: number;
  linesBetweenQueries: 0 | 1 | 2;
  denseOperators: boolean;
  newlineBeforeSemicolon: boolean;
  preserveComments: boolean;
  formatOnSave: boolean;
}

export const FORMAT_OPTIONS_KEY = "mydb.editor.format.v2";
export const LEGACY_FORMAT_OPTIONS_KEY = "mydb.editor.format.v1";
export const FORMAT_CONFIG_VERSION = 2;
export const SQL_FORMAT_SIZE_LIMIT = 100 * 1024;

export const DEFAULT_FORMAT_OPTIONS: SqlFormatOptions = {
  keywordCase: "upper",
  identifierCase: "preserve",
  dataTypeCase: "preserve",
  functionCase: "preserve",
  tabWidth: 2,
  useTabs: false,
  indentStyle: "standard",
  logicalOperatorNewline: "before",
  expressionWidth: 50,
  linesBetweenQueries: 1,
  denseOperators: false,
  newlineBeforeSemicolon: false,
  preserveComments: true,
  formatOnSave: false,
};

function formatCase(
  value: unknown,
  fallback: SqlFormatCase,
): SqlFormatCase {
  return value === "upper" || value === "lower" || value === "preserve"
    ? value
    : fallback;
}

function numberInRange(
  value: unknown,
  fallback: number,
  min: number,
  max: number,
): number {
  const number = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(number)) return fallback;
  return Math.min(max, Math.max(min, Math.round(number)));
}

export function normalizeFormatOptions(value: unknown): SqlFormatOptions {
  const source =
    value && typeof value === "object"
      ? (value as Partial<SqlFormatOptions>)
      : {};
  return {
    keywordCase: formatCase(
      source.keywordCase,
      DEFAULT_FORMAT_OPTIONS.keywordCase,
    ),
    identifierCase: formatCase(
      source.identifierCase,
      DEFAULT_FORMAT_OPTIONS.identifierCase,
    ),
    dataTypeCase: formatCase(
      source.dataTypeCase,
      DEFAULT_FORMAT_OPTIONS.dataTypeCase,
    ),
    functionCase: formatCase(
      source.functionCase,
      DEFAULT_FORMAT_OPTIONS.functionCase,
    ),
    tabWidth: numberInRange(source.tabWidth, 2, 1, 8),
    useTabs: source.useTabs === true,
    indentStyle:
      source.indentStyle === "tabularLeft" ||
      source.indentStyle === "tabularRight"
        ? source.indentStyle
        : "standard",
    logicalOperatorNewline:
      source.logicalOperatorNewline === "after" ? "after" : "before",
    expressionWidth: numberInRange(source.expressionWidth, 50, 20, 200),
    linesBetweenQueries: numberInRange(
      source.linesBetweenQueries,
      1,
      0,
      2,
    ) as 0 | 1 | 2,
    denseOperators: source.denseOperators === true,
    newlineBeforeSemicolon: source.newlineBeforeSemicolon === true,
    preserveComments: source.preserveComments !== false,
    formatOnSave: source.formatOnSave === true,
  };
}

function legacyFormatOptions(value: unknown): SqlFormatOptions {
  const source =
    value && typeof value === "object"
      ? (value as Record<string, unknown>)
      : {};
  return normalizeFormatOptions({
    ...DEFAULT_FORMAT_OPTIONS,
    keywordCase: source.keywordCase,
    tabWidth: source.tabWidth,
    linesBetweenQueries: source.linesBetweenQueries,
    preserveComments: source.preserveComments,
    formatOnSave: false,
  });
}

function readStoredOptions(key: string): unknown {
  const raw = window.localStorage.getItem(key);
  if (!raw) return null;
  try {
    return JSON.parse(raw);
  } catch {
    return null;
  }
}

export function loadFormatOptions(): SqlFormatOptions {
  try {
    const current = readStoredOptions(FORMAT_OPTIONS_KEY);
    if (current !== null) return normalizeFormatOptions(current);
    const legacy = readStoredOptions(LEGACY_FORMAT_OPTIONS_KEY);
    if (legacy !== null) return legacyFormatOptions(legacy);
  } catch {
    // localStorage can be unavailable; fall through to defaults.
  }
  return { ...DEFAULT_FORMAT_OPTIONS };
}

export function saveFormatOptions(options: SqlFormatOptions): void {
  window.localStorage.setItem(
    FORMAT_OPTIONS_KEY,
    JSON.stringify(normalizeFormatOptions(options)),
  );
}

export interface SqlFormatConfigFile {
  version: number;
  options: SqlFormatOptions;
}

export function serializeFormatConfig(
  options: SqlFormatOptions,
): string {
  return JSON.stringify(
    {
      version: FORMAT_CONFIG_VERSION,
      options: normalizeFormatOptions(options),
    } satisfies SqlFormatConfigFile,
    null,
    2,
  );
}

function jsonErrorLocation(
  text: string,
  error: unknown,
): { line: number; column: number } {
  const message = error instanceof Error ? error.message : String(error);
  const match = /position\s+(\d+)/i.exec(message);
  if (!match) return { line: 1, column: 1 };
  const position = Math.min(text.length, Number(match[1]));
  const before = text.slice(0, position);
  const lines = before.split("\n");
  return {
    line: lines.length,
    column: (lines[lines.length - 1]?.length ?? 0) + 1,
  };
}

/// Imports a v2 config, a bare options object, or the v1 flat options.
export function parseFormatConfig(text: string): SqlFormatOptions {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    const { line, column } = jsonErrorLocation(text, error);
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(
      `配置 JSON 解析失败（第 ${line} 行第 ${column} 列）：${message}`,
    );
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("配置必须是 JSON 对象。");
  }
  const record = parsed as Record<string, unknown>;
  const hasWrapper = "version" in record || "options" in record;
  if (hasWrapper) {
    const version = Number(record.version ?? FORMAT_CONFIG_VERSION);
    if (version !== 1 && version !== FORMAT_CONFIG_VERSION) {
      throw new Error(`不支持的格式化配置版本：${String(record.version)}`);
    }
    const options = record.options;
    if (!options || typeof options !== "object" || Array.isArray(options)) {
      throw new Error("配置缺少 options 对象。");
    }
    return normalizeFormatOptions(options);
  }
  return normalizeFormatOptions(record);
}

export function formatDialect(driver: string | null | undefined): SqlFormatDialect {
  if (driver === "mysql") return "mysql";
  if (driver === "postgres") return "postgresql";
  if (driver === "sqlite") return "sqlite";
  return "sql";
}

export async function formatSqlText(
  text: string,
  dialect: SqlFormatDialect,
  options: SqlFormatOptions,
): Promise<string> {
  const guard = formatGuard(text);
  if (guard) throw new Error(guard);
  const normalized = normalizeFormatOptions(options);
  const input = normalized.preserveComments
    ? text
    : stripComments(text);
  const { format } = await import("sql-formatter");
  return format(input, {
    language: dialect === "sql" ? "sql" : dialect,
    tabWidth: normalized.tabWidth,
    useTabs: normalized.useTabs,
    keywordCase: normalized.keywordCase,
    identifierCase: normalized.identifierCase,
    dataTypeCase: normalized.dataTypeCase,
    functionCase: normalized.functionCase,
    indentStyle: normalized.indentStyle,
    logicalOperatorNewline: normalized.logicalOperatorNewline,
    expressionWidth: normalized.expressionWidth,
    linesBetweenQueries: normalized.linesBetweenQueries,
    denseOperators: normalized.denseOperators,
    newlineBeforeSemicolon: normalized.newlineBeforeSemicolon,
  });
}

export function formatGuard(text: string): string {
  const bytes = new TextEncoder().encode(text).length;
  if (bytes > SQL_FORMAT_SIZE_LIMIT) {
    return "SQL 文本超过 100 KB，请缩小选区后再格式化 / 压缩";
  }
  if (/\bDELIMITER\b/i.test(text)) {
    return "包含 DELIMITER 指令，请先拆分脚本或只处理过程体";
  }
  const head = text.replace(/^\s+/, "");
  if (
    /^CREATE\s+(OR\s+REPLACE\s+)?(DEFINER\s*=\s*\S+\s+)?(PROCEDURE|FUNCTION|TRIGGER|EVENT)\b/i.test(
      head,
    ) ||
    /^CREATE\s+(OR\s+REPLACE\s+)?(PROCEDURE|FUNCTION|TRIGGER)\b/i.test(head)
  ) {
    return "过程 / 函数 / 触发器定义暂不自动格式化";
  }
  return "";
}

type Mode =
  | "normal"
  | "single"
  | "double"
  | "backtick"
  | "bracket"
  | "line-comment"
  | "block-comment"
  | "dollar";

interface ScanState {
  mode: Mode;
  dollarTag: string;
}

function dollarTagAt(text: string, index: number): string | null {
  if (text[index] !== "$") return null;
  let cursor = index + 1;
  while (cursor < text.length && /[A-Za-z0-9_]/.test(text[cursor])) cursor += 1;
  if (text[cursor] !== "$") return null;
  return text.slice(index, cursor + 1);
}

/**
 * Lexical compaction. Strings, quoted identifiers, dollar quotes, MySQL
 * executable comments and optimizer hints are copied verbatim. Ordinary
 * comments are removed and runs of whitespace collapse to one space.
 */
export function compressSql(text: string): string {
  const state: ScanState = { mode: "normal", dollarTag: "" };
  let result = "";
  let pendingSpace = false;
  let index = 0;

  const push = (value: string) => {
    if (pendingSpace && result && !result.endsWith(" ") && !result.endsWith("\n")) {
      result += " ";
    }
    pendingSpace = false;
    result += value;
  };

  while (index < text.length) {
    const character = text[index];
    const next = text[index + 1];

    if (state.mode === "normal") {
      if (character === "'" || character === '"' || character === "`") {
        push(character);
        state.mode =
          character === "'" ? "single" : character === '"' ? "double" : "backtick";
        index += 1;
        continue;
      }
      if (character === "[") {
        push(character);
        state.mode = "bracket";
        index += 1;
        continue;
      }
      if (character === "-" && next === "-") {
        state.mode = "line-comment";
        index += 2;
        continue;
      }
      if (character === "#") {
        state.mode = "line-comment";
        index += 1;
        continue;
      }
      if (character === "/" && next === "*") {
        const executable = text[index + 2] === "!" || text[index + 2] === "+";
        if (executable) {
          const end = text.indexOf("*/", index + 2);
          const close = end < 0 ? text.length : end + 2;
          push(text.slice(index, close));
          index = close;
          continue;
        }
        state.mode = "block-comment";
        index += 2;
        continue;
      }
      if (character === "$") {
        const tag = dollarTagAt(text, index);
        if (tag) {
          push(tag);
          state.mode = "dollar";
          state.dollarTag = tag;
          index += tag.length;
          continue;
        }
      }
      if (/\s/.test(character)) {
        pendingSpace = true;
        index += 1;
        continue;
      }
      if (character === ";") {
        result = result.replace(/\s+$/, "");
        result += ";\n";
        pendingSpace = false;
        index += 1;
        while (index < text.length && /\s/.test(text[index])) index += 1;
        continue;
      }
      push(character);
      index += 1;
      continue;
    }

    if (state.mode === "line-comment") {
      if (character === "\n") {
        state.mode = "normal";
        pendingSpace = true;
      }
      index += 1;
      continue;
    }

    if (state.mode === "block-comment") {
      if (character === "*" && next === "/") {
        state.mode = "normal";
        pendingSpace = true;
        index += 2;
      } else {
        index += 1;
      }
      continue;
    }

    if (state.mode === "dollar") {
      if (text.startsWith(state.dollarTag, index)) {
        result += state.dollarTag;
        index += state.dollarTag.length;
        state.mode = "normal";
        state.dollarTag = "";
      } else {
        result += character;
        index += 1;
      }
      continue;
    }

    // Quoted string / identifier.
    result += character;
    if (character === "\\" && state.mode !== "backtick" && index + 1 < text.length) {
      result += text[index + 1];
      index += 2;
      continue;
    }
    const quote =
      state.mode === "single" ? "'" : state.mode === "double" ? '"' : state.mode === "bracket" ? "]" : "`";
    if (character === quote) {
      if (text[index + 1] === quote) {
        result += text[index + 1];
        index += 2;
        continue;
      }
      state.mode = "normal";
    }
    index += 1;
  }

  return result.trimEnd().replace(/\n{3,}/g, "\n\n");
}

/** Removes ordinary comments while keeping strings and executable hints. */
export function stripComments(text: string): string {
  let result = "";
  let index = 0;
  let mode: Mode = "normal";
  let dollarTag = "";
  while (index < text.length) {
    const character = text[index];
    const next = text[index + 1];
    if (mode === "normal") {
      if (character === "'" || character === '"' || character === "`") {
        mode =
          character === "'" ? "single" : character === '"' ? "double" : "backtick";
        result += character;
        index += 1;
        continue;
      }
      if (character === "[") {
        mode = "bracket";
        result += character;
        index += 1;
        continue;
      }
      if (character === "-" && next === "-") {
        mode = "line-comment";
        index += 2;
        continue;
      }
      if (character === "#") {
        mode = "line-comment";
        index += 1;
        continue;
      }
      if (character === "/" && next === "*") {
        if (text[index + 2] === "!" || text[index + 2] === "+") {
          const end = text.indexOf("*/", index + 2);
          const close = end < 0 ? text.length : end + 2;
          result += text.slice(index, close);
          index = close;
          continue;
        }
        mode = "block-comment";
        if (result && !/\s$/.test(result)) result += " ";
        index += 2;
        continue;
      }
      if (character === "$") {
        const tag = dollarTagAt(text, index);
        if (tag) {
          mode = "dollar";
          dollarTag = tag;
          result += tag;
          index += tag.length;
          continue;
        }
      }
      result += character;
      index += 1;
      continue;
    }
    if (mode === "line-comment") {
      if (character === "\n") {
        mode = "normal";
        result += "\n";
      }
      index += 1;
      continue;
    }
    if (mode === "block-comment") {
      if (character === "*" && next === "/") {
        mode = "normal";
        index += 2;
      } else {
        index += 1;
      }
      continue;
    }
    if (mode === "dollar") {
      if (text.startsWith(dollarTag, index)) {
        result += dollarTag;
        index += dollarTag.length;
        mode = "normal";
        dollarTag = "";
      } else {
        result += character;
        index += 1;
      }
      continue;
    }
    result += character;
    if (character === "\\" && mode !== "backtick" && index + 1 < text.length) {
      result += text[index + 1];
      index += 2;
      continue;
    }
    const quote =
      mode === "single" ? "'" : mode === "double" ? '"' : mode === "bracket" ? "]" : "`";
    if (character === quote) {
      if (text[index + 1] === quote) {
        result += text[index + 1];
        index += 2;
        continue;
      }
      mode = "normal";
    }
    index += 1;
  }
  return result;
}