export type AiProvider = "anthropic" | "openai" | "deepseek" | "ollama" | "custom";

export interface AiSettings {
  provider: AiProvider;
  baseUrl: string;
  model: string;
  /// Sampling temperature, 0–1.
  temperature: number;
  /// Maximum output tokens.
  maxTokens: number;
  /// Request timeout in seconds.
  timeoutSeconds: number;
  /// Use provider streaming when true; non-streaming is the fallback for
  /// OpenAI-compatible services that do not support SSE.
  stream: boolean;
}

const STORAGE_KEY = "mydb.aiSettings.v1";

export const AI_DEFAULT_TEMPERATURE = 0.2;
export const AI_DEFAULT_MAX_TOKENS = 2048;
export const AI_DEFAULT_TIMEOUT_SECONDS = 120;

export const AI_PROVIDER_PRESETS: Record<AiProvider, AiSettings> = {
  anthropic: {
    provider: "anthropic",
    baseUrl: "https://api.anthropic.com",
    model: "claude-sonnet-5-5",
    temperature: AI_DEFAULT_TEMPERATURE,
    maxTokens: AI_DEFAULT_MAX_TOKENS,
    timeoutSeconds: AI_DEFAULT_TIMEOUT_SECONDS,
    stream: true,
  },
  openai: {
    provider: "openai",
    baseUrl: "https://api.openai.com/v1",
    model: "gpt-4o-mini",
    temperature: AI_DEFAULT_TEMPERATURE,
    maxTokens: AI_DEFAULT_MAX_TOKENS,
    timeoutSeconds: AI_DEFAULT_TIMEOUT_SECONDS,
    stream: true,
  },
  deepseek: {
    provider: "deepseek",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
    temperature: AI_DEFAULT_TEMPERATURE,
    maxTokens: AI_DEFAULT_MAX_TOKENS,
    timeoutSeconds: AI_DEFAULT_TIMEOUT_SECONDS,
    stream: true,
  },
  ollama: {
    provider: "ollama",
    baseUrl: "http://127.0.0.1:11434/v1",
    model: "llama3.1",
    temperature: AI_DEFAULT_TEMPERATURE,
    maxTokens: AI_DEFAULT_MAX_TOKENS,
    timeoutSeconds: AI_DEFAULT_TIMEOUT_SECONDS,
    stream: true,
  },
  custom: {
    provider: "custom",
    baseUrl: "",
    model: "",
    temperature: AI_DEFAULT_TEMPERATURE,
    maxTokens: AI_DEFAULT_MAX_TOKENS,
    timeoutSeconds: AI_DEFAULT_TIMEOUT_SECONDS,
    stream: true,
  },
};

function clampNumber(value: unknown, fallback: number, min: number, max: number): number {
  const number = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(number)) return fallback;
  return Math.min(max, Math.max(min, number));
}

/** Reads local AI settings defensively; older 0.13.0 payloads are backfilled. */
export function loadAiSettings(): AiSettings {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...AI_PROVIDER_PRESETS.anthropic };
    const parsed = JSON.parse(raw) as Partial<AiSettings>;
    const provider = parsed.provider;
    if (!provider || !(provider in AI_PROVIDER_PRESETS)) {
      return { ...AI_PROVIDER_PRESETS.anthropic };
    }
    const preset = AI_PROVIDER_PRESETS[provider];
    return {
      provider,
      baseUrl: String(parsed.baseUrl ?? preset.baseUrl),
      model: String(parsed.model ?? preset.model),
      temperature: clampNumber(
        parsed.temperature,
        preset.temperature,
        0,
        1,
      ),
      maxTokens: Math.round(
        clampNumber(parsed.maxTokens, preset.maxTokens, 64, 8192),
      ),
      timeoutSeconds: Math.round(
        clampNumber(parsed.timeoutSeconds, preset.timeoutSeconds, 15, 600),
      ),
      stream: typeof parsed.stream === "boolean" ? parsed.stream : preset.stream,
    };
  } catch {
    return { ...AI_PROVIDER_PRESETS.anthropic };
  }
}

export function saveAiSettings(settings: AiSettings): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  } catch {
    // Keep the current session setting when persistence is unavailable.
  }
}

export function aiProviderLabel(provider: AiProvider): string {
  return {
    anthropic: "Claude",
    openai: "OpenAI",
    deepseek: "DeepSeek",
    ollama: "Ollama（本地）",
    custom: "自定义 OpenAI 兼容",
  }[provider];
}
