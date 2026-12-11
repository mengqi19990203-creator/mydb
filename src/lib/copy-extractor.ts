import type { Driver } from "./types";
import { guardFormulaText } from "./csv-safety";
import { qualifiedSqlName } from "./generate-sql";
import {
  qualifiedIdentifier,
  quoteIdentifier,
  sqlLiteral,
} from "./sql-literal";

/// Copy formats are intentionally frontend-only: they never query the
/// database and never write history. SQL text is generated for the clipboard
/// only; callers must not execute it automatically.
export const COPY_EXTRACTOR_IDS = [
  "raw",
  "tsv",
  "tsv-with-headers",
  "csv",
  "csv-with-headers",
  "pipe-separated",
  "dsv",
  "json",
  "json-lines",
  "one-row",
  "sql-in-list",
  "sql-inserts",
  "sql-updates",
  "sql-deletes",
  "sql-deletes-inserts",
  "sql-select",
  "where-clause",
  "markdown",
  "html",
  "xml",
  "pretty",
  "dbunit",
  "php",
] as const;

export type CopyExtractorId = (typeof COPY_EXTRACTOR_IDS)[number];
export type CopyPreference = "smart" | CopyExtractorId;
export type CopySelectionKind = "cells" | "rows" | "columns";

export const COPY_MAX_CELLS = 50_000;
export const COPY_MAX_BYTES = 10 * 1024 * 1024;
export const COPY_PREVIEW_MAX_ROWS = 20;

export interface CopyColumn {
  name: string;
  dataType?: string;
  primaryKey?: boolean;
  autoIncrement?: boolean;
}

export interface CopyDsvOptions {
  columnSeparator: string;
  rowSeparator: string;
  nullText: string;
  quote: string;
  quotePolicy: "minimal" | "always" | "never";
  headerCase: "preserve" | "upper" | "lower";
  escapeFormulas: boolean;
}

export interface CopyExtractorOptions {
  dsv: CopyDsvOptions;
  sql: {
    tableName: string;
    includePrimaryKeys: boolean;
    quoteIdentifiers: boolean;
  };
  json: {
    pretty: boolean;
    valuesOnly: boolean;
  };
  php: {
    variableName: string;
    shortArray: boolean;
  };
  dbunit: {
    tableName: string;
    nullMarker: string;
  };
}

export interface CopyExtractorSettings {
  preference: CopyPreference;
  options: CopyExtractorOptions;
}

export interface CopyInput {
  extractor: CopyExtractorId;
  driver: Driver;
  columns: CopyColumn[];
  rows: unknown[][];
  /// Raw table name (may include schema); SQL formats quote it per driver.
  table?: string;
  database?: string | null;
  schema?: string | null;
  selectionKind: CopySelectionKind;
  options: CopyExtractorOptions;
}

export interface CopyResult {
  text: string;
  html?: string;
  rowCount: number;
  columnCount: number;
}

export const DEFAULT_COPY_OPTIONS: CopyExtractorOptions = {
  dsv: {
    columnSeparator: ",",
    rowSeparator: "\n",
    nullText: "",
    quote: '"',
    quotePolicy: "minimal",
    headerCase: "preserve",
    // Spreadsheet formula injection is unsafe by default; users can opt out
    // per copy in the advanced copy dialog.
    escapeFormulas: true,
  },
  sql: {
    tableName: "",
    includePrimaryKeys: true,
    quoteIdentifiers: true,
  },
  json: { pretty: true, valuesOnly: false },
  php: { variableName: "data", shortArray: true },
  dbunit: { tableName: "table", nullMarker: "[NULL]" },
};

const COPY_EXTRACTOR_LABELS: Record<CopyExtractorId, string> = {
  raw: "原始值",
  tsv: "TSV（制表符）",
  "tsv-with-headers": "TSV（含表头）",
  csv: "CSV",
  "csv-with-headers": "CSV（含表头）",
  "pipe-separated": "竖线分隔",
  dsv: "自定义分隔值",
  json: "JSON 数组",
  "json-lines": "JSON Lines",
  "one-row": "单行分隔值",
  "sql-in-list": "SQL IN 列表",
  "sql-inserts": "SQL INSERT",
  "sql-updates": "SQL UPDATE",
  "sql-deletes": "SQL DELETE",
  "sql-deletes-inserts": "SQL DELETE + INSERT",
  "sql-select": "SQL SELECT",
  "where-clause": "WHERE 条件",
  markdown: "Markdown 表格",
  html: "HTML 表格",
  xml: "XML",
  pretty: "Pretty JSON",
  dbunit: "DbUnit XML",
  php: "PHP 数组",
};

export function copyExtractorLabel(id: CopyExtractorId): string {
  return COPY_EXTRACTOR_LABELS[id] ?? id;
}

export function isSqlCopyExtractor(id: CopyExtractorId): boolean {
  return (
    id === "sql-in-list" ||
    id === "sql-inserts" ||
    id === "sql-updates" ||
    id === "sql-deletes" ||
    id === "sql-deletes-inserts" ||
    id === "sql-select" ||
    id === "where-clause"
  );
}

export function isCopyExtractorId(value: unknown): value is CopyExtractorId {
  return (
    typeof value === "string" &&
    (COPY_EXTRACTOR_IDS as readonly string[]).includes(value)
  );
}

function cloneOptions(options: CopyExtractorOptions): CopyExtractorOptions {
  return JSON.parse(JSON.stringify(options)) as CopyExtractorOptions;
}

export function defaultCopyOptions(): CopyExtractorOptions {
  return cloneOptions(DEFAULT_COPY_OPTIONS);
}

function textOption(
  value: unknown,
  fallback: string,
  maxLength: number,
): string {
  return typeof value === "string" && value.length > 0 && value.length <= maxLength
    ? value
    : fallback;
}

export function normalizeCopyOptions(
  value: unknown,
): CopyExtractorOptions {
  const source =
    value && typeof value === "object"
      ? (value as Partial<CopyExtractorOptions>)
      : {};
  const dsv: Partial<CopyDsvOptions> =
    source.dsv && typeof source.dsv === "object" ? source.dsv : {};
  const sql: Partial<CopyExtractorOptions["sql"]> =
    source.sql && typeof source.sql === "object" ? source.sql : {};
  const json: Partial<CopyExtractorOptions["json"]> =
    source.json && typeof source.json === "object" ? source.json : {};
  const php: Partial<CopyExtractorOptions["php"]> =
    source.php && typeof source.php === "object" ? source.php : {};
  const dbunit: Partial<CopyExtractorOptions["dbunit"]> =
    source.dbunit && typeof source.dbunit === "object" ? source.dbunit : {};
  const quotePolicy =
    dsv.quotePolicy === "always" || dsv.quotePolicy === "never"
      ? dsv.quotePolicy
      : "minimal";
  const headerCase =
    dsv.headerCase === "upper" || dsv.headerCase === "lower"
      ? dsv.headerCase
      : "preserve";
  return {
    dsv: {
      columnSeparator: textOption(dsv.columnSeparator, ",", 8),
      rowSeparator: textOption(dsv.rowSeparator, "\n", 8),
      nullText:
        typeof dsv.nullText === "string" && dsv.nullText.length <= 64
          ? dsv.nullText
          : "",
      quote:
        typeof dsv.quote === "string" && [...dsv.quote].length === 1
          ? dsv.quote
          : '"',
      quotePolicy,
      headerCase,
      escapeFormulas: dsv.escapeFormulas !== false,
    },
    sql: {
      tableName:
        typeof sql.tableName === "string"
          ? sql.tableName.slice(0, 256)
          : "",
      includePrimaryKeys: sql.includePrimaryKeys !== false,
      quoteIdentifiers: sql.quoteIdentifiers !== false,
    },
    json: {
      pretty: json.pretty !== false,
      valuesOnly: json.valuesOnly === true,
    },
    php: {
      variableName: textOption(php.variableName, "data", 80),
      shortArray: php.shortArray !== false,
    },
    dbunit: {
      tableName: textOption(dbunit.tableName, "table", 120),
      nullMarker:
        typeof dbunit.nullMarker === "string" && dbunit.nullMarker.length <= 32
          ? dbunit.nullMarker
          : "[NULL]",
    },
  };
}

const COPY_SETTINGS_KEY = "mydb.copyExtractor.v1";

export function loadCopyExtractorSettings(): CopyExtractorSettings {
  try {
    const raw = localStorage.getItem(COPY_SETTINGS_KEY);
    if (!raw) {
      return { preference: "smart", options: defaultCopyOptions() };
    }
    const parsed = JSON.parse(raw) as Partial<CopyExtractorSettings>;
    const preference =
      parsed.preference === "smart" || isCopyExtractorId(parsed.preference)
        ? parsed.preference
        : "smart";
    return {
      preference,
      options: normalizeCopyOptions(parsed.options),
    };
  } catch {
    return { preference: "smart", options: defaultCopyOptions() };
  }
}

export function saveCopyExtractorSettings(settings: CopyExtractorSettings) {
  localStorage.setItem(
    COPY_SETTINGS_KEY,
    JSON.stringify({
      preference: settings.preference,
      options: normalizeCopyOptions(settings.options),
    }),
  );
}

export function resolveCopyExtractor(
  preference: CopyPreference,
  input: Pick<CopyInput, "columns" | "selectionKind">,
): CopyExtractorId {
  if (preference !== "smart") return preference;
  if (input.columns.length === 1) return "raw";
  return "tsv-with-headers";
}

function cellText(value: unknown): string {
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

function textForJson(value: unknown): unknown {
  return value === undefined ? null : value;
}

function headerName(
  name: string,
  options: CopyDsvOptions,
): string {
  if (options.headerCase === "upper") return name.toUpperCase();
  if (options.headerCase === "lower") return name.toLowerCase();
  return name;
}

function quoteDsvCell(
  value: unknown,
  options: CopyDsvOptions,
  separator: string,
): string {
  if (value === null || value === undefined) {
    const nullText = options.nullText;
    return options.quotePolicy === "always"
      ? `${options.quote}${nullText.replaceAll(
          options.quote,
          options.quote + options.quote,
        )}${options.quote}`
      : nullText;
  }
  let text = cellText(value);
  text = guardFormulaText(text, value, options.escapeFormulas);
  const needsQuote =
    options.quotePolicy === "always" ||
    (options.quotePolicy === "minimal" &&
      (text.includes(separator) ||
        text.includes(options.quote) ||
        /[\r\n]/.test(text)));
  if (!needsQuote || options.quotePolicy === "never") return text;
  return `${options.quote}${text.replaceAll(
    options.quote,
    options.quote + options.quote,
  )}${options.quote}`;
}

function buildDsv(
  input: CopyInput,
  separator: string,
  withHeaders: boolean,
  quote: boolean,
): string {
  const { options } = input;
  const columns = input.columns;
  const lines: string[] = [];
  if (withHeaders) {
    lines.push(
      columns
        .map((column) =>
          quote
            ? quoteDsvCell(
                headerName(column.name, options.dsv),
                options.dsv,
                separator,
              )
            : headerName(column.name, options.dsv),
        )
        .join(separator),
    );
  }
  for (const row of input.rows) {
    lines.push(
      columns
        .map((_column, index) =>
          quote
            ? quoteDsvCell(row[index], options.dsv, separator)
            : cellText(row[index]),
        )
        .join(separator),
    );
  }
  return lines.join(options.dsv.rowSeparator);
}

function sqlTable(input: CopyInput): string {
  const raw = (input.table ?? input.options.sql.tableName).trim();
  if (!raw) {
    throw new Error(
      "请先填写目标表名（可在复制对话框中填写），再生成 SQL。",
    );
  }
  if (!input.options.sql.quoteIdentifiers) return raw;
  if (input.database || input.schema) {
    return qualifiedSqlName(
      input.driver,
      raw,
      input.database ?? undefined,
      input.schema,
    );
  }
  return qualifiedIdentifier(raw, input.driver);
}

function sqlColumnName(input: CopyInput, name: string): string {
  return input.options.sql.quoteIdentifiers
    ? quoteIdentifier(name, input.driver)
    : name;
}

function sqlValue(input: CopyInput, value: unknown): string {
  return sqlLiteral(value, input.driver);
}

function primaryKeyIndexes(input: CopyInput): number[] {
  return input.columns
    .map((column, index) => (column.primaryKey ? index : -1))
    .filter((index) => index >= 0);
}

function sqlInsertText(input: CopyInput): string {
  const table = sqlTable(input);
  const include = input.columns
    .map((column, index) => ({ column, index }))
    .filter(
      (item) =>
        !item.column.autoIncrement &&
        (input.options.sql.includePrimaryKeys || !item.column.primaryKey),
    );
  if (!input.rows.length) return "";
  return input.rows
    .map((row) => {
      if (!include.length) {
        return input.driver === "mysql"
          ? `INSERT INTO ${table} () VALUES ();`
          : `INSERT INTO ${table} DEFAULT VALUES;`;
      }
      const names = include
        .map((item) => sqlColumnName(input, item.column.name))
        .join(", ");
      const values = include
        .map((item) => sqlValue(input, row[item.index]))
        .join(", ");
      return `INSERT INTO ${table} (${names}) VALUES (${values});`;
    })
    .join("\n");
}

function sqlKeyCondition(input: CopyInput, row: unknown[]): string {
  const keys = primaryKeyIndexes(input);
  if (!keys.length) {
    throw new Error(
      "当前数据没有主键信息，无法生成 UPDATE / DELETE；请在表数据中复制，或改用 INSERT。",
    );
  }
  return keys
    .map((index) => {
      const identifier = sqlColumnName(input, input.columns[index].name);
      const value = row[index];
      return value === null || value === undefined
        ? `${identifier} IS NULL`
        : `${identifier} = ${sqlValue(input, value)}`;
    })
    .join(" AND ");
}

function sqlUpdateText(input: CopyInput): string {
  const table = sqlTable(input);
  const updates = input.columns
    .map((column, index) => ({ column, index }))
    .filter(
      (item) =>
        !item.column.primaryKey && !item.column.autoIncrement,
    );
  if (!updates.length) {
    throw new Error("没有可更新的非主键列，无法生成 UPDATE。");
  }
  return input.rows
    .map((row) => {
      const sets = updates
        .map(
          (item) =>
            `${sqlColumnName(input, item.column.name)} = ${sqlValue(
              input,
              row[item.index],
            )}`,
        )
        .join(",\n  ");
      return `UPDATE ${table}\nSET ${sets}\nWHERE ${sqlKeyCondition(
        input,
        row,
      )};`;
    })
    .join("\n");
}

function sqlDeleteText(input: CopyInput): string {
  const table = sqlTable(input);
  return input.rows
    .map(
      (row) => `DELETE FROM ${table}\nWHERE ${sqlKeyCondition(input, row)};`,
    )
    .join("\n");
}

function sqlDeleteInsertText(input: CopyInput): string {
  const table = sqlTable(input);
  return input.rows
    .map((row) => {
      const deletion = `DELETE FROM ${table}\nWHERE ${sqlKeyCondition(
        input,
        row,
      )};`;
      const insertion = sqlInsertText({ ...input, rows: [row] });
      return `${deletion}\n${insertion}`;
    })
    .join("\n");
}

function sqlSelectText(input: CopyInput): string {
  const table = sqlTable(input);
  const keys = primaryKeyIndexes(input);
  const indexes = keys.length
    ? keys
    : input.columns.map((_, index) => index);
  if (!indexes.length) return "";
  return input.rows
    .map((row) => {
      const predicate = indexes
        .map((index) => {
          const identifier = sqlColumnName(
            input,
            input.columns[index].name,
          );
          const value = row[index];
          return value === null || value === undefined
            ? `${identifier} IS NULL`
            : `${identifier} = ${sqlValue(input, value)}`;
        })
        .join(" AND ");
      return `SELECT * FROM ${table}\nWHERE ${predicate};`;
    })
    .join("\n");
}

function prettyJsonText(input: CopyInput): string {
  const valuesOnly =
    input.options.json.valuesOnly && input.columns.length === 1;
  const values = valuesOnly
    ? input.rows.map((row) => textForJson(row[0]))
    : jsonObjects(input);
  return JSON.stringify(values, null, 2);
}

function whereClauseText(input: CopyInput): string {
  const keys = primaryKeyIndexes(input);
  const indexes = keys.length
    ? keys
    : input.columns.map((_, index) => index);
  if (!indexes.length) return "";
  const predicates = input.rows.map((row) =>
    indexes
      .map((index) => {
        const identifier = sqlColumnName(input, input.columns[index].name);
        const value = row[index];
        return value === null || value === undefined
          ? `${identifier} IS NULL`
          : `${identifier} = ${sqlValue(input, value)}`;
      })
      .join(" AND "),
  );
  if (!predicates.length) return "";
  if (predicates.length === 1) return `WHERE ${predicates[0]}`;
  return `WHERE (${predicates.join(") OR (")})`;
}

function jsonObjects(input: CopyInput): Array<Record<string, unknown>> {
  return input.rows.map((row) => {
    const object: Record<string, unknown> = {};
    input.columns.forEach((column, index) => {
      object[column.name] = textForJson(row[index]);
    });
    return object;
  });
}

function jsonText(input: CopyInput, lines: boolean): string {
  const valuesOnly =
    input.options.json.valuesOnly && input.columns.length === 1;
  const values = valuesOnly
    ? input.rows.map((row) => textForJson(row[0]))
    : jsonObjects(input);
  if (lines) {
    return values
      .map((value) => JSON.stringify(value))
      .join("\n");
  }
  return JSON.stringify(
    values,
    null,
    input.options.json.pretty ? 2 : 0,
  );
}

function markdownText(input: CopyInput): string {
  const escape = (value: unknown) =>
    cellText(value)
      .replaceAll("\\", "\\\\")
      .replaceAll("|", "\\|")
      .replaceAll("[", "\\[")
      .replaceAll("]", "\\]")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replace(/\r?\n/g, "<br>");
  const names = input.columns.map((column) => escape(column.name));
  const lines = [
    `| ${names.join(" | ")} |`,
    `| ${names.map(() => "---").join(" | ")} |`,
  ];
  for (const row of input.rows) {
    lines.push(
      `| ${input.columns
        .map((_, index) => escape(row[index]))
        .join(" | ")} |`,
    );
  }
  return lines.join("\n");
}

function escapeHtml(value: unknown): string {
  return cellText(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function htmlTable(input: CopyInput): string {
  const guard = (value: unknown) =>
    escapeHtml(
      guardFormulaText(cellText(value), value, input.options.dsv.escapeFormulas),
    );
  const head = input.columns
    .map((column) => `<th>${guard(column.name)}</th>`)
    .join("");
  const body = input.rows
    .map(
      (row) =>
        `<tr>${input.columns
          .map((_, index) => `<td>${guard(row[index])}</td>`)
          .join("")}</tr>`,
    )
    .join("\n");
  return `<table>\n<thead><tr>${head}</tr></thead>\n<tbody>\n${body}\n</tbody>\n</table>`;
}

function escapeXml(value: unknown): string {
  return cellText(value)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&apos;");
}

function xmlText(input: CopyInput): string {
  const lines = ['<?xml version="1.0" encoding="UTF-8"?>', "<rows>"];
  for (const row of input.rows) {
    lines.push("  <row>");
    input.columns.forEach((column, index) => {
      lines.push(
        `    <column name="${escapeXml(column.name)}">${escapeXml(
          row[index],
        )}</column>`,
      );
    });
    lines.push("  </row>");
  }
  lines.push("</rows>");
  return lines.join("\n");
}

function xmlElementName(value: string): string {
  if (!/^[A-Za-z_][A-Za-z0-9_.-]*$/.test(value)) {
    throw new Error(
      `表名「${value}」不是合法的 XML 元素名，请在复制对话框中填写有效表名。`,
    );
  }
  return value;
}

function dbunitText(input: CopyInput): string {
  const raw =
    (input.table ?? input.options.dbunit.tableName).trim() ||
    input.options.dbunit.tableName;
  const table = xmlElementName(raw);
  const lines = ["<dataset>"];
  for (const row of input.rows) {
    const attributes = input.columns
      .map((column, index) => {
        const value = row[index];
        const text =
          value === null || value === undefined
            ? input.options.dbunit.nullMarker
            : cellText(value);
        return ` ${xmlElementName(column.name)}="${escapeXml(text)}"`;
      })
      .join("");
    lines.push(`  <${table}${attributes} />`);
  }
  lines.push("</dataset>");
  return lines.join("\n");
}

function phpValue(value: unknown, quoteChar: "'" | '"'): string {
  if (value === null || value === undefined) return "null";
  if (typeof value === "number" || typeof value === "bigint") {
    return String(value);
  }
  if (typeof value === "boolean") return value ? "true" : "false";
  const text =
    typeof value === "object" ? cellText(value) : String(value);
  return `${quoteChar}${text
    .replaceAll("\\", "\\\\")
    .replaceAll(quoteChar, `\\${quoteChar}`)}${quoteChar}`;
}

function phpText(input: CopyInput): string {
  const variable = input.options.php.variableName.trim() || "data";
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(variable)) {
    throw new Error(
      "PHP 变量名必须以字母或下划线开头，只能包含字母、数字和下划线。",
    );
  }
  const names = new Set<string>();
  for (const column of input.columns) {
    if (names.has(column.name)) {
      throw new Error(
        `列名「${column.name}」重复，PHP 数组键会互相覆盖；请先给列起不同别名。`,
      );
    }
    names.add(column.name);
  }
  const short = input.options.php.shortArray;
  const open = short ? "[" : "array(";
  const close = short ? "]" : ")";
  const lines = [`<?php`, `$${variable} = ${open}`];
  for (const row of input.rows) {
    const entries = input.columns
      .map(
        (column, index) =>
          `'${column.name.replaceAll("\\", "\\\\").replaceAll("'", "\\'")}' => ${phpValue(
            row[index],
            "'",
          )}`,
      )
      .join(", ");
    lines.push(`    ${open}${entries}${close},`);
  }
  lines.push(`${close};`);
  return lines.join("\n");
}

function buildByExtractor(input: CopyInput): CopyResult {
  const extractor = input.extractor;
  let text = "";
  let html: string | undefined;
  switch (extractor) {
    case "raw":
      text = input.rows
        .map((row) =>
          row
            .map((value) =>
              guardFormulaText(
                cellText(value),
                value,
                input.options.dsv.escapeFormulas,
              ),
            )
            .join("\t"),
        )
        .join(input.options.dsv.rowSeparator);
      break;
    case "tsv":
      text = buildDsv(input, "\t", false, true);
      break;
    case "tsv-with-headers":
      text = buildDsv(input, "\t", true, true);
      break;
    case "csv":
      text = buildDsv(
        input,
        input.options.dsv.columnSeparator,
        false,
        true,
      );
      break;
    case "csv-with-headers":
      text = buildDsv(
        input,
        input.options.dsv.columnSeparator,
        true,
        true,
      );
      break;
    case "pipe-separated":
      text = buildDsv(input, "|", false, true);
      break;
    case "dsv":
      text = buildDsv(
        input,
        input.options.dsv.columnSeparator,
        false,
        true,
      );
      break;
    case "json":
      text = jsonText(input, false);
      break;
    case "json-lines":
      text = jsonText(input, true);
      break;
    case "one-row":
      text = buildDsv(
        input,
        input.options.dsv.columnSeparator,
        false,
        true,
      );
      break;
    case "sql-in-list": {
      if (input.columns.length !== 1) {
        throw new Error("SQL IN 列表只支持单列选区。");
      }
      text = `(${input.rows
        .map((row) => sqlValue(input, row[0]))
        .join(", ")})`;
      break;
    }
    case "sql-inserts":
      text = sqlInsertText(input);
      break;
    case "sql-updates":
      text = sqlUpdateText(input);
      break;
    case "sql-deletes":
      text = sqlDeleteText(input);
      break;
    case "sql-deletes-inserts":
      text = sqlDeleteInsertText(input);
      break;
    case "sql-select":
      text = sqlSelectText(input);
      break;
    case "where-clause":
      text = whereClauseText(input);
      break;
    case "markdown":
      text = markdownText(input);
      break;
    case "html":
      text = htmlTable(input);
      html = text;
      break;
    case "xml":
      text = xmlText(input);
      break;
    case "pretty":
      text = prettyJsonText(input);
      break;
    case "dbunit":
      text = dbunitText(input);
      break;
    case "php":
      text = phpText(input);
      break;
    default:
      text = "";
  }
  return {
    text,
    html,
    rowCount: input.rows.length,
    columnCount: input.columns.length,
  };
}

export function buildCopyResult(input: CopyInput): CopyResult {
  if (!input.columns.length) {
    throw new Error("当前没有可复制的列。");
  }
  if (input.rows.length * input.columns.length > COPY_MAX_CELLS) {
    throw new Error(
      `选区超过 ${COPY_MAX_CELLS.toLocaleString("zh-CN")} 个单元格，请缩小范围后重试。`,
    );
  }
  const result = buildByExtractor(input);
  if (
    new TextEncoder().encode(result.text).length > COPY_MAX_BYTES
  ) {
    throw new Error("复制内容超过 10 MB，请缩小选区。");
  }
  return result;
}
