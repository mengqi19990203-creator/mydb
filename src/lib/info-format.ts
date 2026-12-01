import type { InfoField, InfoSection, ObjectInfo, ServerInfo } from "./types";

const COPY_LIMIT = 64_000;

export function formatBytes(value: number): string {
  if (!Number.isFinite(value)) return String(value);
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  if (value < 1024 * 1024 * 1024) {
    return `${(value / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${(value / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatCount(value: number): string {
  if (!Number.isFinite(value)) return String(value);
  return value.toLocaleString("zh-CN");
}

export function formatDuration(value: number): string {
  if (!Number.isFinite(value) || value < 0) return String(value);
  const seconds = Math.floor(value);
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3_600);
  const minutes = Math.floor((seconds % 3_600) / 60);
  const rest = seconds % 60;
  if (days) return `${days} 天 ${hours} 小时`;
  if (hours) return `${hours} 小时 ${minutes} 分`;
  if (minutes) return `${minutes} 分 ${rest} 秒`;
  return `${rest} 秒`;
}

export function displayInfoValue(field: InfoField): string {
  const raw = field.value ?? "";
  if (field.kind === "bytes") {
    const value = Number(raw);
    return Number.isFinite(value) ? formatBytes(value) : raw;
  }
  if (field.kind === "count") {
    const value = Number(raw);
    return Number.isFinite(value) ? formatCount(value) : raw;
  }
  if (field.kind === "duration") {
    const value = Number(raw);
    return Number.isFinite(value) ? formatDuration(value) : raw;
  }
  return raw || "—";
}

export function infoSectionsToText(
  header: string[],
  sections: InfoSection[],
): string {
  const lines: string[] = [...header];
  for (const section of sections) {
    lines.push("", `【${section.title}】`);
    if (section.error) lines.push(`错误：${section.error}`);
    for (const field of section.fields) {
      lines.push(`${field.label}：${displayInfoValue(field)}`);
    }
    if (section.note) lines.push(`备注：${section.note}`);
  }
  const text = lines.join("\n");
  return text.length > COPY_LIMIT
    ? `${text.slice(0, COPY_LIMIT)}\n…（已截断）`
    : text;
}

export function serverInfoToText(info: ServerInfo): string {
  return infoSectionsToText(
    [
      `连接：${info.connectionName}`,
      `驱动：${info.driver}`,
      `目标：${info.target}`,
      `范围：${info.scope}`,
      `只读：${info.readOnly ? "是" : "否"}`,
      `生成时间：${info.generatedAt}`,
      "注意：请确认接收方可信。",
    ],
    info.sections,
  );
}

export function objectInfoToText(info: ObjectInfo): string {
  return infoSectionsToText(
    [
      `对象：${info.kind} ${info.name}`,
      `驱动：${info.driver}`,
      `范围：${info.scope}`,
      `生成时间：${info.generatedAt}`,
    ],
    info.sections,
  );
}
