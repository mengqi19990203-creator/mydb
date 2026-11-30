export interface AiMessageSegment {
  type: "text" | "code";
  text: string;
  language: string;
}

const FENCE_PATTERN = /```([^\n`]*)\n([\s\S]*?)```/g;

/// Splits a model reply into plain text and fenced code blocks so the dialog
/// can render code without dangerously injecting HTML.
export function splitAiMessage(content: string): AiMessageSegment[] {
  const segments: AiMessageSegment[] = [];
  let last = 0;
  for (const match of content.matchAll(FENCE_PATTERN)) {
    const index = match.index ?? 0;
    if (index > last) {
      segments.push({
        type: "text",
        text: content.slice(last, index).trim(),
        language: "",
      });
    }
    const body = (match[2] ?? "").replace(/\n$/, "");
    if (body.trim()) {
      segments.push({
        type: "code",
        text: body,
        language: (match[1] ?? "").trim().toLowerCase(),
      });
    }
    last = index + match[0].length;
  }
  const rest = content.slice(last).trim();
  if (rest) {
    segments.push({ type: "text", text: rest, language: "" });
  }
  return segments.length
    ? segments.filter((segment) => segment.text.trim())
    : [{ type: "text", text: content, language: "" }];
}

export function aiCodeLanguageLabel(language: string): string {
  if (!language) return "代码";
  if (["sql"].includes(language)) return "SQL";
  if (["js", "javascript", "mongosh", "mongo"].includes(language)) {
    return "MongoDB";
  }
  if (["bash", "shell", "sh", "redis"].includes(language)) return "命令";
  return language.toUpperCase();
}
