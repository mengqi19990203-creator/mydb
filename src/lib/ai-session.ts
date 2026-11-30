export interface AiChatTurn {
  role: "user" | "assistant";
  content: string;
}

interface StoredSession {
  key: string;
  updatedAt: number;
  turns: AiChatTurn[];
}

const STORAGE_KEY = "mydb.aiSessions.v1";
const MAX_TURNS = 20;
const MAX_SESSIONS = 20;

const sessions = new Map<string, AiChatTurn[]>();
const updatedAt = new Map<string, number>();

function validTurn(value: unknown): AiChatTurn | null {
  if (!value || typeof value !== "object") return null;
  const turn = value as Record<string, unknown>;
  if (turn.role !== "user" && turn.role !== "assistant") return null;
  if (typeof turn.content !== "string") return null;
  return { role: turn.role, content: turn.content };
}

function loadStored(): void {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as {
      version?: number;
      sessions?: StoredSession[];
    };
    if (!parsed || parsed.version !== 1 || !Array.isArray(parsed.sessions)) {
      return;
    }
    for (const item of parsed.sessions) {
      if (!item || typeof item.key !== "string" || !item.key) continue;
      if (typeof item.updatedAt !== "number") continue;
      if (!Array.isArray(item.turns)) continue;
      const turns = item.turns
        .map(validTurn)
        .filter((turn): turn is AiChatTurn => Boolean(turn))
        .slice(-MAX_TURNS);
      if (!turns.length) continue;
      sessions.set(item.key, turns);
      updatedAt.set(item.key, item.updatedAt);
    }
  } catch {
    // Corrupt or unavailable storage just starts with an empty conversation.
  }
}

function persist(): void {
  try {
    const items: StoredSession[] = [...sessions.entries()]
      .map(([key, turns]) => ({
        key,
        turns,
        updatedAt: updatedAt.get(key) ?? 0,
      }))
      .sort((left, right) => right.updatedAt - left.updatedAt)
      .slice(0, MAX_SESSIONS);
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({ version: 1, sessions: items }),
    );
  } catch {
    // Persistence is best-effort; the in-memory session still works.
  }
}

loadStored();

export function loadAiSession(key: string): AiChatTurn[] {
  return [...(sessions.get(key) ?? [])];
}

export function saveAiSession(key: string, turns: AiChatTurn[]): void {
  const trimmed = turns
    .filter((turn) => turn.content.trim())
    .map((turn) => ({
      role: turn.role,
      content: turn.content.slice(0, 20_000),
    }))
    .slice(-MAX_TURNS);
  if (trimmed.length) {
    sessions.set(key, trimmed);
    updatedAt.set(key, Date.now());
  } else {
    sessions.delete(key);
    updatedAt.delete(key);
  }
  persist();
}

export function clearAiSession(key: string): void {
  sessions.delete(key);
  updatedAt.delete(key);
  persist();
}
