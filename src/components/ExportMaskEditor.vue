<script setup lang="ts">
import { computed, ref, watch } from "vue";
import {
  EXPORT_MASK_KINDS,
  EXPORT_MASK_LABELS,
  maskExportValue,
  type ExportMaskKind,
  type ExportMaskRule,
} from "../lib/export-mask";

const props = withDefaults(
  defineProps<{
    columns: string[];
    /** Sample rows used for the inline preview; aligned with `columns`. */
    rows?: readonly (readonly unknown[])[];
    rules: ExportMaskRule[];
    enabled: boolean;
    disabled?: boolean;
  }>(),
  { rows: () => [], disabled: false },
);

const emit = defineEmits<{
  "update:rules": [rules: ExportMaskRule[]];
  "update:enabled": [enabled: boolean];
}>();

const localRules = ref<ExportMaskRule[]>([]);
const open = ref(false);
const filter = ref("");

watch(
  () => props.rules,
  (rules) => {
    localRules.value = rules.map((rule) => ({ ...rule }));
  },
  { immediate: true },
);

const configuredCount = computed(() => localRules.value.length);
const visibleColumns = computed(() => {
  const query = filter.value.trim().toLowerCase();
  if (!query) return props.columns;
  return props.columns.filter((column) =>
    column.toLowerCase().includes(query),
  );
});

const kinds = EXPORT_MASK_KINDS.map((kind) => ({
  value: kind,
  label: EXPORT_MASK_LABELS[kind],
}));

function ruleFor(column: string): ExportMaskRule | undefined {
  return localRules.value.find((rule) => rule.column === column);
}

function kindOf(column: string): ExportMaskKind | "none" {
  return ruleFor(column)?.kind ?? "none";
}

function defaultRule(column: string, kind: ExportMaskKind): ExportMaskRule {
  if (kind === "keep") {
    return {
      column,
      kind,
      keepStart: 0,
      keepEnd: 4,
      maskChar: "*",
    };
  }
  if (kind === "custom") {
    return { column, kind, pattern: "\\d", replacement: "*" };
  }
  return { column, kind };
}

function emitRules(next: ExportMaskRule[]) {
  localRules.value = next;
  emit(
    "update:rules",
    next.map((rule) => ({ ...rule })),
  );
}

function setKind(column: string, rawKind: string) {
  const kind = rawKind as ExportMaskKind | "none";
  if (kind === "none") {
    const next = localRules.value.filter((rule) => rule.column !== column);
    emitRules(next);
    if (!next.length) emit("update:enabled", false);
    return;
  }
  if (!EXPORT_MASK_KINDS.includes(kind)) return;
  const existing = ruleFor(column);
  const next = existing
    ? localRules.value.map((rule) =>
        rule.column === column
          ? { ...defaultRule(column, kind) }
          : rule,
      )
    : [...localRules.value, defaultRule(column, kind)];
  emitRules(next);
  if (!props.enabled) emit("update:enabled", true);
}

function patchRule(column: string, patch: Partial<ExportMaskRule>) {
  const next = localRules.value.map((rule) =>
    rule.column === column ? { ...rule, ...patch } : rule,
  );
  emitRules(next);
}

function patchNumber(
  column: string,
  key: "keepStart" | "keepEnd",
  event: Event,
) {
  const value = Number((event.target as HTMLInputElement).value);
  if (!Number.isFinite(value)) return;
  const clamped = Math.max(0, Math.min(64, Math.floor(value)));
  patchRule(
    column,
    key === "keepStart" ? { keepStart: clamped } : { keepEnd: clamped },
  );
}

function patchText(
  column: string,
  key: "pattern" | "replacement",
  event: Event,
) {
  const value = (event.target as HTMLInputElement).value;
  patchRule(
    column,
    key === "pattern" ? { pattern: value } : { replacement: value },
  );
}

function patchMaskChar(column: string, event: Event) {
  const value = (event.target as HTMLSelectElement).value;
  patchRule(column, { maskChar: value === "•" ? "•" : "*" });
}

function customIssue(column: string): string {
  const rule = ruleFor(column);
  if (!rule || rule.kind !== "custom") return "";
  if (!rule.pattern) return "正则不能为空，导出时会忽略该列";
  try {
    new RegExp(rule.pattern);
    return "";
  } catch {
    return "正则无效，导出时会忽略该列";
  }
}

function sampleText(value: unknown): string {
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

function truncate(text: string, limit = 42): string {
  const chars = [...text];
  return chars.length > limit
    ? `${chars.slice(0, limit).join("")}…`
    : text;
}

function previewText(column: string): string {
  const rule = ruleFor(column);
  if (!rule) return "";
  const index = props.columns.indexOf(column);
  if (index < 0) return "";
  for (const row of props.rows.slice(0, 200)) {
    const value = row[index];
    if (value === null || value === undefined || value === "") continue;
    const after = maskExportValue(value, rule);
    return `示例：${truncate(sampleText(value))} → ${truncate(
      String(after ?? ""),
    )}`;
  }
  return "暂无预览数据（导出时按此规则处理）";
}

function toggleEnabled(checked: boolean) {
  if (checked && !configuredCount.value) return;
  emit("update:enabled", checked);
}
</script>

<template>
  <div class="export-mask">
    <div class="export-mask-head">
      <span class="export-label">脱敏</span>
      <label class="export-check">
        <input
          type="checkbox"
          :checked="enabled"
          :disabled="disabled || !configuredCount"
          @change="toggleEnabled(($event.target as HTMLInputElement).checked)"
        />
        <span>导出时应用脱敏规则</span>
      </label>
      <button
        type="button"
        class="button ghost compact"
        :disabled="disabled"
        @click="open = !open"
      >
        配置规则（{{ configuredCount }}）
      </button>
    </div>

    <p class="export-mask-hint">
      只改写导出文件中的值；网格显示、数据库和执行历史不受影响。规则按连接 +
      表保存。流式导出（全部匹配 / 对象导出）使用 Rust 正则，不支持后行断言和反向引用。
    </p>

    <div v-if="open" class="export-mask-panel">
      <input
        v-model="filter"
        class="export-mask-search"
        type="search"
        placeholder="搜索列名…"
        spellcheck="false"
      />
      <p v-if="!columns.length" class="hint">没有可配置的列。</p>
      <p v-else-if="!visibleColumns.length" class="hint">没有匹配的列。</p>
      <div
        v-for="column in visibleColumns"
        :key="column"
        class="export-mask-row"
      >
        <span class="export-mask-column" :title="column">{{ column }}</span>
        <select
          :value="kindOf(column)"
          :disabled="disabled"
          :aria-label="`${column} 的脱敏规则`"
          @change="
            setKind(column, ($event.target as HTMLSelectElement).value)
          "
        >
          <option value="none">不脱敏</option>
          <option v-for="kind in kinds" :key="kind.value" :value="kind.value">
            {{ kind.label }}
          </option>
        </select>
        <template v-if="kindOf(column) === 'keep'">
          <label class="export-mask-inline">
            前
            <input
              type="number"
              min="0"
              max="64"
              :value="ruleFor(column)?.keepStart ?? 0"
              :disabled="disabled"
              @change="
                patchNumber(column, 'keepStart', $event)
              "
            />
          </label>
          <label class="export-mask-inline">
            后
            <input
              type="number"
              min="0"
              max="64"
              :value="ruleFor(column)?.keepEnd ?? 4"
              :disabled="disabled"
              @change="
                patchNumber(column, 'keepEnd', $event)
              "
            />
          </label>
          <select
            :value="ruleFor(column)?.maskChar ?? '*'"
            :disabled="disabled"
            :aria-label="`${column} 的掩码字符`"
            @change="patchMaskChar(column, $event)"
          >
            <option value="*">*</option>
            <option value="•">•</option>
          </select>
        </template>
        <template v-else-if="kindOf(column) === 'custom'">
          <input
            class="export-mask-pattern"
            type="text"
            :value="ruleFor(column)?.pattern ?? ''"
            :disabled="disabled"
            :aria-label="`${column} 的脱敏正则`"
            placeholder="正则，例如 \\d"
            spellcheck="false"
            @change="patchText(column, 'pattern', $event)"
          />
          <input
            class="export-mask-replacement"
            type="text"
            :value="ruleFor(column)?.replacement ?? '***'"
            :disabled="disabled"
            :aria-label="`${column} 的脱敏替换文本`"
            placeholder="替换为"
            spellcheck="false"
            @change="patchText(column, 'replacement', $event)"
          />
        </template>
        <span v-else></span>
        <p v-if="ruleFor(column)" class="export-mask-preview">
          {{ previewText(column) }}
          <span v-if="customIssue(column)" class="export-mask-error">
            · {{ customIssue(column) }}
          </span>
        </p>
      </div>
    </div>
  </div>
</template>
