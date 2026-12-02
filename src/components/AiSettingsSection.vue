<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import {
  AI_DEFAULT_MAX_TOKENS,
  AI_DEFAULT_TEMPERATURE,
  AI_DEFAULT_TIMEOUT_SECONDS,
  AI_PROVIDER_PRESETS,
  aiProviderLabel,
  loadAiSettings,
  saveAiSettings,
  type AiProvider,
  type AiSettings,
} from "../lib/ai-settings";

const settings = ref<AiSettings>(loadAiSettings());
const apiKey = ref("");
const hasKey = ref(false);
const saving = ref(false);
const testing = ref(false);
const message = ref("");
const error = ref("");
const modelOptions = ref<string[]>([]);
const modelsLoading = ref(false);
const modelsError = ref("");
let keyCheckTimer = 0;

const providerOptions = Object.keys(AI_PROVIDER_PRESETS) as AiProvider[];
const needsKey = computed(() => settings.value.provider !== "ollama");
const insecureBaseUrl = computed(() => {
  const raw = settings.value.baseUrl.trim();
  if (!/^http:\/\//i.test(raw)) return false;
  try {
    const host = new URL(raw).hostname.toLowerCase();
    return !["localhost", "127.0.0.1", "::1", "[::1]"].includes(host);
  } catch {
    return false;
  }
});

function clamp(value: number, min: number, max: number, fallback: number): number {
  if (!Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(min, value));
}

function normalizeSettings(): void {
  settings.value.temperature = clamp(
    settings.value.temperature,
    0,
    1,
    AI_DEFAULT_TEMPERATURE,
  );
  settings.value.maxTokens = Math.round(
    clamp(settings.value.maxTokens, 64, 8192, AI_DEFAULT_MAX_TOKENS),
  );
  settings.value.timeoutSeconds = Math.round(
    clamp(settings.value.timeoutSeconds, 15, 600, AI_DEFAULT_TIMEOUT_SECONDS),
  );
}

async function refreshKeyState() {
  try {
    hasKey.value = await api.aiHasApiKey(
      settings.value.provider,
      settings.value.baseUrl,
    );
  } catch {
    hasKey.value = false;
  }
}

watch(
  [() => settings.value.provider, () => settings.value.baseUrl],
  () => {
    modelOptions.value = [];
    modelsError.value = "";
    window.clearTimeout(keyCheckTimer);
    keyCheckTimer = window.setTimeout(() => {
      void refreshKeyState();
    }, 300);
  },
  { immediate: true },
);

function changeProvider() {
  settings.value = { ...AI_PROVIDER_PRESETS[settings.value.provider] };
  modelOptions.value = [];
  modelsError.value = "";
  message.value = "";
  error.value = "";
}

async function fetchModels() {
  modelsLoading.value = true;
  modelsError.value = "";
  message.value = "";
  try {
    if (apiKey.value.trim()) {
      await api.aiSaveApiKey(
        settings.value.provider,
        settings.value.baseUrl,
        apiKey.value.trim(),
      );
      apiKey.value = "";
      await refreshKeyState();
    }
    modelOptions.value = await api.aiListModels(
      settings.value.provider,
      settings.value.baseUrl,
    );
    if (!modelOptions.value.includes(settings.value.model)) {
      settings.value.model = modelOptions.value[0] ?? settings.value.model;
    }
    message.value = `已获取 ${modelOptions.value.length} 个模型`;
  } catch (reason) {
    modelsError.value = String(reason);
  } finally {
    modelsLoading.value = false;
  }
}

async function save() {
  saving.value = true;
  message.value = "";
  error.value = "";
  normalizeSettings();
  try {
    if (apiKey.value.trim()) {
      await api.aiSaveApiKey(
        settings.value.provider,
        settings.value.baseUrl,
        apiKey.value.trim(),
      );
      apiKey.value = "";
      await refreshKeyState();
    }
    saveAiSettings(settings.value);
    message.value = "AI 设置已保存";
  } catch (reason) {
    error.value = String(reason);
  } finally {
    saving.value = false;
  }
}

async function clearKey() {
  try {
    await api.aiSaveApiKey(
      settings.value.provider,
      settings.value.baseUrl,
      "",
    );
    apiKey.value = "";
    await refreshKeyState();
    message.value = "已清除当前供应商 / Base URL 的 API Key";
  } catch (reason) {
    error.value = String(reason);
  }
}

async function test() {
  testing.value = true;
  message.value = "";
  error.value = "";
  normalizeSettings();
  try {
    if (apiKey.value.trim()) {
      await api.aiSaveApiKey(
        settings.value.provider,
        settings.value.baseUrl,
        apiKey.value.trim(),
      );
      apiKey.value = "";
      await refreshKeyState();
    }
    saveAiSettings(settings.value);
    const reply = await api.aiChat({
      provider: settings.value.provider,
      baseUrl: settings.value.baseUrl,
      model: settings.value.model,
      systemPrompt: "You are a connectivity test. Reply with exactly OK.",
      userPrompt: "Reply with exactly OK.",
      maxTokens: Math.max(16, Math.min(settings.value.maxTokens, 256)),
      temperature: 0,
      timeoutSeconds: settings.value.timeoutSeconds,
    });
    message.value = `连接成功：${reply.trim().slice(0, 80)}`;
  } catch (reason) {
    error.value = String(reason);
  } finally {
    testing.value = false;
  }
}

onMounted(() => void refreshKeyState());
onBeforeUnmount(() => window.clearTimeout(keyCheckTimer));
</script>

<template>
  <section class="settings-section ai-settings-section">
    <div class="settings-section-head">
      <h3>AI SQL 助手</h3>
      <span class="hint">用户自带模型与 API Key；不自动执行 SQL</span>
    </div>
    <div class="ai-settings-grid">
      <label>
        供应商
        <select v-model="settings.provider" @change="changeProvider">
          <option v-for="provider in providerOptions" :key="provider" :value="provider">
            {{ aiProviderLabel(provider) }}
          </option>
        </select>
      </label>
      <label>
        Base URL
        <input v-model="settings.baseUrl" placeholder="https://…" spellcheck="false" />
      </label>
      <label>
        模型
        <span class="ai-model-row">
          <input
            v-model="settings.model"
            placeholder="model-name"
            spellcheck="false"
            :list="modelOptions.length ? 'ai-model-options' : undefined"
          />
          <button
            class="button ghost compact"
            :disabled="modelsLoading || !settings.baseUrl"
            :title="settings.baseUrl ? '从供应商获取模型列表' : '请先填写 Base URL'"
            @click="fetchModels"
          >
            {{ modelsLoading ? "获取中…" : "获取模型" }}
          </button>
        </span>
        <datalist v-if="modelOptions.length" id="ai-model-options">
          <option v-for="model in modelOptions" :key="model" :value="model" />
        </datalist>
      </label>
      <label>
        API Key
        <input
          v-model="apiKey"
          type="password"
          autocomplete="new-password"
          :placeholder="
            hasKey
              ? '已为当前供应商 / Base URL 保存，留空保持不变'
              : needsKey
                ? '填写 API Key'
                : '本地 Ollama 可留空'
          "
        />
      </label>
      <label>
        温度（0–1）
        <input
          v-model.number="settings.temperature"
          type="number"
          min="0"
          max="1"
          step="0.1"
        />
      </label>
      <label>
        最大输出 tokens
        <input
          v-model.number="settings.maxTokens"
          type="number"
          min="64"
          max="8192"
          step="64"
        />
      </label>
      <label>
        请求超时（秒）
        <input
          v-model.number="settings.timeoutSeconds"
          type="number"
          min="15"
          max="600"
          step="15"
        />
      </label>
      <label class="ai-stream-toggle">
        <span>流式输出</span>
        <span class="checkbox-row">
          <input v-model="settings.stream" type="checkbox" />
          逐字显示；不兼容的服务可关闭后重试
        </span>
      </label>
    </div>
    <p v-if="insecureBaseUrl" class="data-message warning">
      当前 Base URL 使用明文 HTTP，API Key、SQL 与数据库上下文会以明文在网络上传输。生产环境请改用 HTTPS；只有本机 Ollama 等回环地址可以继续使用 HTTP。
    </p>
    <p class="hint">
      Key 按「供应商 + Base URL」分别保存在系统钥匙串 / 开发版本机凭据文件；从 0.13.0 升级后旧版单槽 Key 不会自动复用，需要为当前供应商重新填写一次。只发送当前 SQL、方言、库 / 模式与所选上下文，默认不发送结果行；AI 对话记录保存在本机 localStorage，可在对话框内清空。
    </p>
    <div class="ai-settings-actions">
      <button class="button ghost compact" :disabled="saving" @click="save">
        {{ saving ? "保存中…" : "保存设置" }}
      </button>
      <button class="button ghost compact" :disabled="testing || !settings.baseUrl || !settings.model" @click="test">
        <Icon name="bolt" :size="12" />
        {{ testing ? "测试中…" : "测试连接" }}
      </button>
      <button v-if="hasKey" class="button ghost compact danger-text" @click="clearKey">
        清除当前 Key
      </button>
      <span v-if="message" class="hint">{{ message }}</span>
      <span v-if="modelsError" class="data-message warning">{{ modelsError }}</span>
      <span v-if="error" class="data-message warning">{{ error }}</span>
    </div>
  </section>
</template>
