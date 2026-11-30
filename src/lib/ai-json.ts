/**
 * Extracts the first JSON value from a model reply. Models commonly wrap
 * JSON in prose or a fenced code block; plain text is still tried first.
 */
export function extractAiJson(text: string): unknown {
  const trimmed = text.trim();
  const attempts: string[] = [trimmed];
  for (const match of trimmed.matchAll(/```(?:json)?\s*([\s\S]*?)```/gi)) {
    if (match[1]) attempts.push(match[1].trim());
  }
  const objectStart = trimmed.indexOf("{");
  const objectEnd = trimmed.lastIndexOf("}");
  if (objectStart >= 0 && objectEnd > objectStart) {
    attempts.push(trimmed.slice(objectStart, objectEnd + 1));
  }
  const arrayStart = trimmed.indexOf("[");
  const arrayEnd = trimmed.lastIndexOf("]");
  if (arrayStart >= 0 && arrayEnd > arrayStart) {
    attempts.push(trimmed.slice(arrayStart, arrayEnd + 1));
  }
  for (const attempt of attempts) {
    try {
      return JSON.parse(attempt);
    } catch {
      // Try the next candidate.
    }
  }
  throw new Error("模型返回的不是合法 JSON，请重试或换个说法。");
}
