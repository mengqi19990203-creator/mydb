<script setup lang="ts">
import { computed, ref } from "vue";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import { loadAiSettings } from "../lib/ai-settings";
import {
  buildAiFilterPrompt,
  buildAiMongoFilterPrompt,
  parseAiFilterResponse,
  parseAiMongoFilterResponse,
  type AiFilterColumn,
  type AiFilterCondition,
  type AiFilterKind,
} from "../lib/ai-filter";
import type { Driver } from "../lib/types";

const props = withDefaults(
  defineProps<{
    kind: AiFilterKind | "mongo";
    columns?: AiFilterColumn[];
    fields?: string[];
    driver?: Driver;
  }>(),
  {
    columns: () => [],
    fields: () => [],
    driver: "sqlite",
  },
);

const emit = defineEmits<{
  "apply-conditions": [conditions: AiFilterCondition[]];
  "apply-mongo": [filter: string];
}>();

const description = ref("");
const loading = ref(false);
const error = ref("");
const notice = ref("");

const placeholder = computed(() => {
  if (props.kind === "mongo") {
    return "例如：状态为 paid、金额大于 100，且最近 7 天创建";
  }
  if (props.kind === "where") {
    return "例如：金额大于 100 且状态不是 cancelled";
  }
  return "例如：状态为 paid 且金额大于 100";
});

async function generate() {
  if (!description.value.trim() || loading.value) return;
  const settings = loadAiSettings();
  if (!settings.baseUrl || !settings.model) {
    error.value = "请先在设置中心配置 AI 供应商、Base URL 和模型。";
    return;
  }
  loading.value = true;
  error.value = "";
  notice.value = "";
  try {
    const prompt =
      props.kind === "mongo"
        ? buildAiMongoFilterPrompt(description.value, props.fields)
        : buildAiFilterPrompt({
            kind: props.kind,
            description: description.value,
            columns: props.columns,
            driver: props.driver,
          });
    const text = await api.aiChat({
      provider: settings.provider,
      baseUrl: settings.baseUrl,
      model: settings.model,
      systemPrompt: prompt.systemPrompt,
      userPrompt: prompt.userPrompt,
      maxTokens: 800,
      temperature: 0.1,
      timeoutSeconds: settings.timeoutSeconds,
      history: [],
    });
    if (props.kind === "mongo") {
      const filter = parseAiMongoFilterResponse(text);
      emit("apply-mongo", filter);
      notice.value =
        "已填入筛选 JSON；请确认后手动查询。只发送了字段名与描述。";
    } else {
      const parsed = parseAiFilterResponse(
        text,
        props.kind,
        props.columns,
      );
      emit("apply-conditions", parsed.conditions);
      notice.value =
        props.kind === "where"
          ? `已生成 ${parsed.conditions.length} 个条件；确认 WHERE 后点「应用筛选」。只发送了列名与描述。`
          : `已生成 ${parsed.conditions.length} 个条件；可在下方调整。只发送了列名与描述。`;
    }
    description.value = "";
  } catch (reason) {
    error.value = String(reason);
  } finally {
    loading.value = false;
  }
}
</script>

<template>
  <div class="ai-filter-prompt">
    <div class="ai-filter-row">
      <Icon name="bolt" :size="13" />
      <input
        v-model="description"
        :placeholder="placeholder"
        aria-label="用自然语言描述筛选条件"
        spellcheck="false"
        :disabled="loading"
        @keydown.enter.prevent="generate"
      />
      <button
        class="button ghost compact"
        :disabled="loading || !description.trim()"
        @click="generate"
      >
        {{ loading ? "生成中…" : "AI 生成" }}
      </button>
    </div>
    <p v-if="error" class="data-message warning ai-filter-message">
      {{ error }}
    </p>
    <p v-else-if="notice" class="hint ai-filter-message">{{ notice }}</p>
    <p v-else class="hint ai-filter-hint">
      只发送列名与描述，不发送数据行；结果只在本地应用，不执行 SQL。
    </p>
  </div>
</template>

<style scoped>
.ai-filter-prompt {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1 1 100%;
  min-width: 0;
}

.ai-filter-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.ai-filter-row > svg {
  flex: none;
  color: var(--accent);
}

.ai-filter-row input {
  flex: 1;
  min-width: 120px;
}

.ai-filter-message,
.ai-filter-hint {
  margin: 0;
  font-size: 10px;
}
</style>
