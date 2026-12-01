// Portions derived from DBX (Apache-2.0); modified for mydb.
// Reference: apps/desktop/src/lib/gridSnapshot/gridSnapshot.ts and
// apps/desktop/src/lib/codeSnapshot/codeSnapshot.ts (snapshotElementToPng).

import { writeBinaryFile } from "./api";

export type GridSnapshotAppearance = "light" | "dark";

export interface GridSnapshotSource {
  columns: string[];
  rows: unknown[][];
  title?: string;
}

export interface GridSnapshotOptions {
  appearance: GridSnapshotAppearance;
  showTrafficLights?: boolean;
  showFieldNames?: boolean;
  showRowNumbers?: boolean;
  wrapCells?: boolean;
  transpose?: boolean;
  stripedRows?: boolean;
  compact?: boolean;
  fieldNameLabel?: string;
}

const SNAPSHOT_BACKGROUND: Record<GridSnapshotAppearance, string> = {
  light: "#ffffff",
  dark: "#0f1115",
};

const SNAPSHOT_BAR_BACKGROUND: Record<GridSnapshotAppearance, string> = {
  light: "#f5f6f8",
  dark: "#171a20",
};

const SNAPSHOT_TEXT: Record<GridSnapshotAppearance, string> = {
  light: "#1f2329",
  dark: "#e6e9ef",
};

const SNAPSHOT_MUTED: Record<GridSnapshotAppearance, string> = {
  light: "#5c6470",
  dark: "#949cab",
};

const SNAPSHOT_BORDER: Record<GridSnapshotAppearance, string> = {
  light: "#d6d9df",
  dark: "#2b303a",
};

const SNAPSHOT_HEADER: Record<GridSnapshotAppearance, string> = {
  light: "#eef0f3",
  dark: "#1b1f27",
};

const SNAPSHOT_STRIPED_ROW: Record<GridSnapshotAppearance, string> = {
  light: "#f7f8fa",
  dark: "#14171d",
};

const SNAPSHOT_ROW_NUMBER: Record<GridSnapshotAppearance, string> = {
  light: "#f1f2f5",
  dark: "#191d25",
};

const TRAFFIC_LIGHT_COLORS = ["#ff5f57", "#febc2e", "#28c840"] as const;

const MAX_EXPORT_PIXEL_RATIO = 2;
const MAX_EXPORT_CANVAS_EDGE = 16_384;
const MAX_EXPORT_CANVAS_PIXELS = 64 * 1024 * 1024;

export const MAX_SNAPSHOT_ROWS = 2000;

export const GRID_SNAPSHOT_CSS = `
.mydb-grid-snapshot,
.mydb-grid-snapshot * { box-sizing: border-box; }
.mydb-grid-snapshot {
  display: inline-block;
  width: max-content;
  min-width: 100%;
  border: 1px solid var(--mydb-grid-snapshot-border);
  border-radius: 8px;
  overflow: hidden;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  line-height: 1.4;
  text-align: left;
  box-shadow: 0 8px 24px rgba(0, 0, 0, .28);
}
.mydb-grid-snapshot__bar { display: flex; width: 100%; align-items: center; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--mydb-grid-snapshot-border); }
.mydb-grid-snapshot__dot { width: 12px; height: 12px; border-radius: 50%; flex: none; }
.mydb-grid-snapshot__title { margin-left: 4px; font-size: 12px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.mydb-grid-snapshot__table { border-collapse: separate; border-spacing: 0; table-layout: auto; width: 100%; line-height: 1.4; }
.mydb-grid-snapshot__cell { border-right: 1px solid var(--mydb-grid-snapshot-border); border-bottom: 1px solid var(--mydb-grid-snapshot-border); padding: 7px 10px; white-space: nowrap; vertical-align: top; line-height: 1.4; }
.mydb-grid-snapshot__cell--wrapped { max-width: 420px; white-space: pre-wrap; overflow-wrap: anywhere; }
.mydb-grid-snapshot__cell:last-child { border-right: 0; }
.mydb-grid-snapshot__table tbody tr:last-child .mydb-grid-snapshot__cell { border-bottom: 0; }
.mydb-grid-snapshot__cell--header { font-weight: 600; white-space: nowrap; }
.mydb-grid-snapshot__column { display: flex; min-width: 0; flex-direction: column; }
.mydb-grid-snapshot__column-name { line-height: 16px; }
.mydb-grid-snapshot__cell--row-number { width: 1%; min-width: 42px; text-align: right; font-variant-numeric: tabular-nums; user-select: none; }
.mydb-grid-snapshot__cell--null { font-style: italic; }
`;

function escapeHtml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

export function formatGridSnapshotValue(value: unknown): string {
  if (value === null || value === undefined) return "NULL";
  if (typeof value === "boolean") return value ? "true" : "false";
  if (typeof value === "object") {
    try {
      return JSON.stringify(value);
    } catch {
      return String(value);
    }
  }
  return String(value);
}

function isNullValue(value: unknown): boolean {
  return value === null || value === undefined;
}

function renderSnapshotBar(
  title: string | undefined,
  appearance: GridSnapshotAppearance,
  showTrafficLights: boolean,
): string {
  const dots = showTrafficLights
    ? TRAFFIC_LIGHT_COLORS.map(
        (color) =>
          `<span class="mydb-grid-snapshot__dot" style="background:${color}"></span>`,
      ).join("")
    : "";
  const titleHtml = title
    ? `<span class="mydb-grid-snapshot__title" style="color:${SNAPSHOT_MUTED[appearance]}">${escapeHtml(title)}</span>`
    : "";
  return `<div class="mydb-grid-snapshot__bar" style="background:${SNAPSHOT_BAR_BACKGROUND[appearance]};color:${SNAPSHOT_MUTED[appearance]}">${dots}${titleHtml}</div>`;
}

/** Render a self-contained snapshot table for the current grid view. */
export function renderGridSnapshotHtml(
  source: GridSnapshotSource,
  options: GridSnapshotOptions,
): string {
  const appearance = options.appearance;
  const showFieldNames = options.showFieldNames !== false;
  const transpose = options.transpose === true;
  const showRowNumbers = options.showRowNumbers !== false;
  const wrapCells = options.wrapCells === true;
  const compact = options.compact === true;
  const cellPadding = compact ? "3px 8px" : "4px 12px";
  const lastRowCellPadding = compact ? "3px 8px 5px" : "4px 12px 6px";
  const headerPadding = compact ? "4px 8px" : "6px 8px";
  const fontSize = compact ? "12px" : "13px";
  const rowNumberHeader = showRowNumbers
    ? `<th class="mydb-grid-snapshot__cell mydb-grid-snapshot__cell--header mydb-grid-snapshot__cell--row-number" style="background:${SNAPSHOT_HEADER[appearance]};color:${SNAPSHOT_MUTED[appearance]};padding:${headerPadding}">#</th>`
    : "";
  const renderFieldCell = (
    column: string,
    tag: "th" | "td",
  ): string =>
    `<${tag} class="mydb-grid-snapshot__cell mydb-grid-snapshot__cell--header" style="background:${SNAPSHOT_HEADER[appearance]};color:${SNAPSHOT_TEXT[appearance]};padding:${headerPadding}"><span class="mydb-grid-snapshot__column"><span class="mydb-grid-snapshot__column-name">${escapeHtml(column)}</span></span></${tag}>`;
  const header = transpose
    ? `<thead><tr>${rowNumberHeader}${
        showFieldNames
          ? `<th class="mydb-grid-snapshot__cell mydb-grid-snapshot__cell--header" style="background:${SNAPSHOT_HEADER[appearance]};color:${SNAPSHOT_TEXT[appearance]};padding:${headerPadding}"><span class="mydb-grid-snapshot__column"><span class="mydb-grid-snapshot__column-name">${escapeHtml(options.fieldNameLabel ?? "字段")}</span></span></th>`
          : ""
      }${source.rows
        .map(
          (_, rowIndex) =>
            `<th class="mydb-grid-snapshot__cell mydb-grid-snapshot__cell--header" style="background:${SNAPSHOT_HEADER[appearance]};color:${SNAPSHOT_TEXT[appearance]};padding:${headerPadding}"><span class="mydb-grid-snapshot__column"><span class="mydb-grid-snapshot__column-name">#${rowIndex + 1}</span></span></th>`,
        )
        .join("")}</tr></thead>`
    : showFieldNames
      ? `<thead><tr>${rowNumberHeader}${source.columns
          .map((column) => renderFieldCell(column, "th"))
          .join("")}</tr></thead>`
      : "";
  const displayRows: unknown[][] = transpose
    ? source.columns.map((_, columnIndex) =>
        source.rows.map((row) => row[columnIndex] ?? null),
      )
    : source.rows;
  const body = displayRows
    .map((row, rowIndex) => {
      const isLastRow = rowIndex === displayRows.length - 1;
      const rowPadding = isLastRow ? lastRowCellPadding : cellPadding;
      const rowBackground =
        options.stripedRows !== false && rowIndex % 2 === 1
          ? SNAPSHOT_STRIPED_ROW[appearance]
          : SNAPSHOT_BACKGROUND[appearance];
      return `<tr style="background:${rowBackground}">${
        showRowNumbers
          ? `<td class="mydb-grid-snapshot__cell mydb-grid-snapshot__cell--row-number" style="background:${SNAPSHOT_ROW_NUMBER[appearance]};color:${SNAPSHOT_MUTED[appearance]};padding:${rowPadding}">${rowIndex + 1}</td>`
          : ""
      }${
        transpose && showFieldNames
          ? renderFieldCell(source.columns[rowIndex] ?? "", "td")
          : ""
      }${row
        .map((value) => {
          const nullClass = isNullValue(value)
            ? " mydb-grid-snapshot__cell--null"
            : "";
          return `<td class="mydb-grid-snapshot__cell${wrapCells ? " mydb-grid-snapshot__cell--wrapped" : ""}${nullClass}" style="color:${isNullValue(value) ? SNAPSHOT_MUTED[appearance] : SNAPSHOT_TEXT[appearance]};padding:${rowPadding}">${escapeHtml(formatGridSnapshotValue(value))}</td>`;
        })
        .join("")}</tr>`;
    })
    .join("");
  const bar =
    options.showTrafficLights !== false || source.title
      ? renderSnapshotBar(
          source.title,
          appearance,
          options.showTrafficLights !== false,
        )
      : "";
  return `<style>${GRID_SNAPSHOT_CSS}</style><div class="mydb-grid-snapshot" data-snapshot-appearance="${appearance}" style="background:${SNAPSHOT_BACKGROUND[appearance]};font-size:${fontSize};color:${SNAPSHOT_TEXT[appearance]};--mydb-grid-snapshot-border:${SNAPSHOT_BORDER[appearance]}">${bar}<table class="mydb-grid-snapshot__table">${header}<tbody>${body}</tbody></table></div>`;
}

/** Convert a snapshot DOM element into a PNG data URL. */
export async function snapshotElementToPng(
  element: HTMLElement,
): Promise<string> {
  const domtoimage = (await import("dom-to-image-more")).default;
  const rect =
    typeof element.getBoundingClientRect === "function"
      ? element.getBoundingClientRect()
      : null;
  let borderTop = 0;
  let borderBottom = 0;
  if (
    typeof window !== "undefined" &&
    typeof window.getComputedStyle === "function"
  ) {
    try {
      const computedStyle = window.getComputedStyle(element);
      borderTop = parseFloat(computedStyle.borderTopWidth) || 0;
      borderBottom = parseFloat(computedStyle.borderBottomWidth) || 0;
    } catch {
      // Ignore non-DOM environments.
    }
  }

  let width = Math.max(
    element.offsetWidth || 0,
    element.scrollWidth || 0,
    rect ? Math.ceil(rect.width) : 0,
  );
  let height = Math.max(
    element.offsetHeight || 0,
    element.scrollHeight || 0,
    (element.scrollHeight || 0) + Math.ceil(borderTop + borderBottom),
    rect ? Math.ceil(rect.height) : 0,
  );

  // The preview scrolls, so the exported canvas must cover the full table
  // rather than the visible viewport.
  const lastRow = element.querySelector("tr:last-child");
  if (rect && lastRow && typeof lastRow.getBoundingClientRect === "function") {
    const rowRect = lastRow.getBoundingClientRect();
    const requiredHeight =
      Math.ceil(rowRect.bottom - rect.top) + Math.ceil(borderBottom);
    if (requiredHeight > height) height = requiredHeight;
  }
  if (width <= 0 || height <= 0) {
    throw new Error("快照内容为空，无法生成图片");
  }

  const basePixels = width * height;
  const targetScale = Math.min(
    MAX_EXPORT_PIXEL_RATIO,
    Math.max(
      1,
      typeof window === "undefined" ? 1 : window.devicePixelRatio || 1,
    ),
  );
  const scale = Math.min(
    targetScale,
    MAX_EXPORT_CANVAS_EDGE / width,
    MAX_EXPORT_CANVAS_EDGE / height,
    Math.sqrt(MAX_EXPORT_CANVAS_PIXELS / basePixels),
  );
  return domtoimage.toPng(element, {
    quality: 1,
    width,
    height,
    scale,
    onclone: (clone: Node) => {
      if (clone && (clone as HTMLElement).style) {
        // Prevent a rigid fixed height from clipping table rows inside
        // overflow:hidden.
        (clone as HTMLElement).style.height = "auto";
        (clone as HTMLElement).style.minHeight = `${height}px`;
      }
    },
    style: {
      width: `${width}px`,
      height: `${height}px`,
    },
  });
}

export function pngDataUrlToBytes(dataUrl: string): Uint8Array {
  const comma = dataUrl.indexOf(",");
  if (comma < 0) throw new Error("PNG 数据无效");
  const binary = atob(dataUrl.slice(comma + 1));
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

export function bytesToHex(bytes: Uint8Array): string {
  let hex = "";
  for (const byte of bytes) hex += byte.toString(16).padStart(2, "0");
  return hex;
}

export async function copyPngDataUrlToClipboard(dataUrl: string): Promise<void> {
  const bytes = pngDataUrlToBytes(dataUrl);
  try {
    const { writeImage } = await import(
      "@tauri-apps/plugin-clipboard-manager"
    );
    await writeImage(bytes);
    return;
  } catch (reason) {
    // Fall through to the Web Clipboard API so browser-based checks can
    // still copy the image when the Tauri capability is unavailable.
    if (
      typeof ClipboardItem !== "undefined" &&
      navigator.clipboard?.write
    ) {
      const buffer = bytes.buffer.slice(
        bytes.byteOffset,
        bytes.byteOffset + bytes.byteLength,
      ) as ArrayBuffer;
      const blob = new Blob([buffer], { type: "image/png" });
      await navigator.clipboard.write([
        new ClipboardItem({ "image/png": blob }),
      ]);
      return;
    }
    throw reason;
  }
}

export async function savePngDataUrlToFile(
  dataUrl: string,
  defaultName: string,
): Promise<boolean> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  const path = await save({
    defaultPath: defaultName,
    filters: [{ name: "PNG", extensions: ["png"] }],
  });
  if (!path) return false;
  const bytes = pngDataUrlToBytes(dataUrl);
  await writeBinaryFile(path, bytesToHex(bytes));
  return true;
}

export function sanitizeSnapshotFileName(value: string): string {
  return value.replace(/[\\/:*?"<>|\n\r\t]/g, "-").trim() || "grid-snapshot";
}
