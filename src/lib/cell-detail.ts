/// Value inspection for the cell detail dialog. Everything here runs on
/// values already loaded into the grid; no database request is made.

export type CellEncoding =
  | "utf-8"
  | "utf-16le"
  | "utf-16be"
  | "gbk"
  | "windows-1252";

export const CELL_ENCODINGS: Array<{ value: CellEncoding; label: string }> = [
  { value: "utf-8", label: "UTF-8" },
  { value: "utf-16le", label: "UTF-16 LE" },
  { value: "utf-16be", label: "UTF-16 BE" },
  { value: "gbk", label: "GBK" },
  { value: "windows-1252", label: "Windows-1252" },
];

export type CellBytesSource = "utf8" | "hex" | "data-uri" | "none";

export interface CellValueInfo {
  kind: "null" | "json" | "text" | "html" | "image" | "binary-placeholder";
  text: string;
  bytes: Uint8Array | null;
  bytesSource: CellBytesSource;
  mime: string | null;
  blobSize: number | null;
  json: unknown;
  isJson: boolean;
  isHtml: boolean;
  isImage: boolean;
}

const BLOB_PATTERN = /^<BLOB (\d+) bytes>$/i;
const HEX_PATTERN = /^0x[0-9a-fA-F\s]+$/;
const DATA_URI_PATTERN = /^data:([^;,]+)?(;base64)?,([\s\S]*)$/i;

export function valueToText(value: unknown): string {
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

export function parseHexBytes(text: string): Uint8Array | null {
  const trimmed = text.trim();
  if (!HEX_PATTERN.test(trimmed)) return null;
  const hex = trimmed.slice(2).replace(/\s+/g, "");
  if (!hex || hex.length % 2 !== 0) return null;
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

export function base64ToBytes(text: string): Uint8Array | null {
  const compact = text.replace(/\s+/g, "");
  if (!compact) return null;
  try {
    const binary = atob(compact);
    const bytes = new Uint8Array(binary.length);
    for (let index = 0; index < binary.length; index += 1) {
      bytes[index] = binary.charCodeAt(index);
    }
    return bytes;
  } catch {
    return null;
  }
}

export function bytesToBase64(bytes: Uint8Array): string {
  const chunks: string[] = [];
  const chunk = 0x8000;
  for (let index = 0; index < bytes.length; index += chunk) {
    chunks.push(
      String.fromCharCode(...bytes.subarray(index, index + chunk)),
    );
  }
  return btoa(chunks.join(""));
}

export function bytesToDataUrl(
  bytes: Uint8Array,
  mime: string,
): string {
  return `data:${mime};base64,${bytesToBase64(bytes)}`;
}

function dataUriBytes(
  text: string,
): { bytes: Uint8Array; mime: string } | null {
  const match = DATA_URI_PATTERN.exec(text.trim());
  if (!match) return null;
  const mime = match[1] || "text/plain";
  const payload = match[3] ?? "";
  if (match[2]) {
    const bytes = base64ToBytes(payload);
    return bytes ? { bytes, mime } : null;
  }
  try {
    const decoded = decodeURIComponent(payload);
    return { bytes: new TextEncoder().encode(decoded), mime };
  } catch {
    return null;
  }
}

export function sniffImageMime(bytes: Uint8Array): string | null {
  if (bytes.length >= 8) {
    if (
      bytes[0] === 0x89 &&
      bytes[1] === 0x50 &&
      bytes[2] === 0x4e &&
      bytes[3] === 0x47
    ) {
      return "image/png";
    }
    if (
      bytes[0] === 0x47 &&
      bytes[1] === 0x49 &&
      bytes[2] === 0x46 &&
      bytes[3] === 0x38
    ) {
      return "image/gif";
    }
    if (
      bytes[0] === 0x52 &&
      bytes[1] === 0x49 &&
      bytes[2] === 0x46 &&
      bytes[3] === 0x46 &&
      bytes[8] === 0x57 &&
      bytes[9] === 0x45 &&
      bytes[10] === 0x42 &&
      bytes[11] === 0x50
    ) {
      return "image/webp";
    }
  }
  if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) {
    return "image/jpeg";
  }
  if (bytes.length >= 2 && bytes[0] === 0x42 && bytes[1] === 0x4d) {
    return "image/bmp";
  }
  const head = new TextDecoder("utf-8", { fatal: false })
    .decode(bytes.subarray(0, 512))
    .trim()
    .toLowerCase();
  if (head.startsWith("<svg") || (head.startsWith("<?xml") && head.includes("<svg"))) {
    return "image/svg+xml";
  }
  return null;
}

export function looksLikeHtml(text: string): boolean {
  const trimmed = text.trim();
  if (!trimmed.startsWith("<")) return false;
  return /<\/?[a-z][\s\S]*>/i.test(trimmed);
}

export function parseJsonValue(value: unknown): {
  ok: boolean;
  parsed: unknown;
} {
  if (value === null || value === undefined) return { ok: false, parsed: null };
  if (typeof value === "object") return { ok: true, parsed: value };
  if (typeof value !== "string") return { ok: false, parsed: null };
  const text = value.trim();
  if (!text.startsWith("{") && !text.startsWith("[")) {
    return { ok: false, parsed: null };
  }
  try {
    return { ok: true, parsed: JSON.parse(text) };
  } catch {
    return { ok: false, parsed: null };
  }
}

export function inspectCellValue(
  value: unknown,
  dataType?: string,
): CellValueInfo {
  const nullValue = value === null || value === undefined;
  const text = valueToText(value);
  const json = parseJsonValue(value);
  const blobMatch = typeof value === "string" ? BLOB_PATTERN.exec(value) : null;
  const blobSize = blobMatch ? Number(blobMatch[1]) : null;
  const hexBytes = typeof value === "string" ? parseHexBytes(value) : null;
  const dataUri = typeof value === "string" ? dataUriBytes(value) : null;
  let bytes: Uint8Array | null = null;
  let bytesSource: CellBytesSource = "none";
  let mime: string | null = null;
  if (dataUri) {
    bytes = dataUri.bytes;
    bytesSource = "data-uri";
    mime = dataUri.mime;
  } else if (hexBytes) {
    bytes = hexBytes;
    bytesSource = "hex";
    mime = sniffImageMime(hexBytes);
  } else if (!nullValue && blobSize === null) {
    bytes = new TextEncoder().encode(text);
    bytesSource = "utf8";
    mime = sniffImageMime(bytes);
  }
  const typeHintsBinary = /blob|binary|bytea|image/i.test(
    dataType?.trim() ?? "",
  );
  const isImage =
    (mime?.startsWith("image/") ?? false) ||
    (typeHintsBinary && mime !== null);
  const isHtml =
    !isImage && bytesSource === "utf8" && looksLikeHtml(text);
  const kind: CellValueInfo["kind"] = nullValue
    ? "null"
    : isImage
      ? "image"
      : blobSize !== null
        ? "binary-placeholder"
        : isHtml
          ? "html"
          : json.ok
            ? "json"
            : "text";
  return {
    kind,
    text,
    bytes,
    bytesSource,
    mime: mime ?? (dataUri?.mime ?? null),
    blobSize,
    json: json.parsed,
    isJson: json.ok,
    isHtml,
    isImage,
  };
}

export function bytesToHex(bytes: Uint8Array): string {
  let output = "";
  for (const byte of bytes) {
    output += byte.toString(16).toUpperCase().padStart(2, "0");
  }
  return output;
}

/// Builds the same detail model from raw bytes, used after the table data
/// dialog fetches a BLOB that was not present in the page payload.
export function inspectCellBytes(
  bytes: Uint8Array,
  _dataType?: string,
): CellValueInfo {
  const text = decodeBytes(bytes, "utf-8").text;
  const mime = sniffImageMime(bytes);
  const json = parseJsonValue(text);
  const isImage = mime?.startsWith("image/") ?? false;
  const isHtml = !isImage && looksLikeHtml(text);
  const kind: CellValueInfo["kind"] = isImage
    ? "image"
    : isHtml
      ? "html"
      : json.ok
        ? "json"
        : "text";
  return {
    kind,
    text,
    bytes,
    bytesSource: "hex",
    mime,
    blobSize: null,
    json: json.parsed,
    isJson: json.ok,
    isHtml,
    isImage,
  };
}

export interface DecodeResult {
  text: string;
  fallback: boolean;
}

export function decodeBytes(
  bytes: Uint8Array,
  encoding: CellEncoding,
): DecodeResult {
  try {
    return {
      text: new TextDecoder(encoding, { fatal: false }).decode(bytes),
      fallback: false,
    };
  } catch {
    return {
      text: new TextDecoder("utf-8", { fatal: false }).decode(bytes),
      fallback: true,
    };
  }
}

export function hexDumpText(
  bytes: Uint8Array,
  maxBytes = 512 * 1024,
): string {
  const limit = Math.min(bytes.length, maxBytes);
  const lines: string[] = [];
  for (let offset = 0; offset < limit; offset += 16) {
    const slice = bytes.subarray(offset, Math.min(offset + 16, limit));
    const hex = Array.from(slice)
      .map((byte) => byte.toString(16).toUpperCase().padStart(2, "0"))
      .join(" ")
      .padEnd(47, " ");
    let ascii = "";
    for (const byte of slice) {
      ascii += byte >= 32 && byte <= 126 ? String.fromCharCode(byte) : ".";
    }
    lines.push(
      `${offset.toString(16).toUpperCase().padStart(8, "0")}  ${hex}  |${ascii}|`,
    );
  }
  if (bytes.length > limit) {
    lines.push(`… 已省略 ${bytes.length - limit} 字节`);
  }
  return lines.join("\n");
}

export function formatByteSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export function escapeHtml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

/// The sandbox blocks scripts, but `<meta http-equiv="refresh">` still makes
/// the preview frame navigate to a remote URL (IP/timing leak and attacker
/// content inside the viewer). Parse the fragment and drop refresh metas;
/// character references in attribute values are decoded by the parser, so this
/// also catches obfuscated forms a simple regex would miss.
function stripMetaRefresh(html: string): string {
  const fallback = () =>
    html.replace(
      /<meta\b[^>]*http-equiv\s*=\s*["']?\s*refresh[^>]*>/gi,
      "",
    );
  if (typeof DOMParser === "undefined") return fallback();
  try {
    const doc = new DOMParser().parseFromString(html, "text/html");
    for (const meta of Array.from(doc.querySelectorAll("meta[http-equiv]"))) {
      if ((meta.getAttribute("http-equiv") ?? "").trim().toLowerCase() === "refresh") {
        meta.remove();
      }
    }
    return `${doc.head.innerHTML}${doc.body.innerHTML}`;
  } catch {
    return fallback();
  }
}

/// Sandboxed HTML preview document: no scripts, forms, popups or external
/// network requests. Styles are allowed so pasted HTML renders reasonably.
export function htmlPreviewDocument(html: string): string {
  return [
    "<!doctype html>",
    '<html><head><meta charset="utf-8" />',
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; img-src data:; font-src data:;" />',
    "<style>html,body{margin:0;padding:12px;background:#fff;color:#222;font:13px/1.5 system-ui,sans-serif;} img{max-width:100%;}</style>",
    "</head><body>",
    stripMetaRefresh(html),
    "</body></html>",
  ].join("");
}
