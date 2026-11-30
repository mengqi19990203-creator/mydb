<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
import {
  COPY_EXTRACTOR_IDS,
  COPY_PREVIEW_MAX_ROWS,
  buildCopyResult,
  copyExtractorLabel,
  defaultCopyOptions,
  isSqlCopyExtractor,
  loadCopyExtractorSettings,
  resolveCopyExtractor,
  saveCopyExtractorSettings,
  type CopyExtractorId,
  type CopyExtractorOptions,
  type CopyInput,
  type CopyPreference,
  type CopyResult,
} from "../lib/copy-extractor";

const props = defineProps<{
  open: boolean;
  mode: "configure" | "advanced";
  input: CopyInput | null;
  initialExtractor?: CopyPreference;
}>();

const emit = defineEmits<{
  close: [];
  copy: [result: CopyResult];
  saved: [];
}>();

const selected = ref<CopyPreference>("smart");
const draft = ref<CopyExtractorOptions>(defaultCopyOptions());
const tableName = ref("");
const error = ref("");

function cloneOptions(value: CopyExtractorOptions): CopyExtractorOptions {
  return JSON.parse(JSON.stringify(value)) as CopyExtractorOptions;
}

function effectiveOptions(): CopyExtractorOptions {
  const options = cloneOptions(draft.value);
  options.sql.tableName = tableName.value.trim();
  return options;
}

function resolvedExtractor(): CopyExtractorId | null {
  if (!props.input) return null;
  if (selected.value === "smart") {
    return resolveCopyExtractor("smart", props.input);
  }
  return selected.value;
}

function buildInput(limit?: number): CopyInput | null {
  if (!props.input) return null;
  const extractor = resolvedExtractor();
  if (!extractor) return null;
  return {
    ...props.input,
    extractor,
    options: effectiveOptions(),
    rows:
      limit === undefined
        ? props.input.rows
        : props.input.rows.slice(0, limit),
  };
}

const previewText = computed(() => {
  if (!props.open) return "";
  const input = buildInput(COPY_PREVIEW_MAX_ROWS);
  if (!input) return "当前没有可预览的选区。";
  try {
    const result = buildCopyResult(input);
    return result.text || "（空）";
  } catch (reason) {
    return String(reason);
  }
});

const previewTruncated = computed(
  () =>
    Boolean(props.input) &&
    (props.input?.rows.length ?? 0) > COPY_PREVIEW_MAX_ROWS,
);

const sqlSelected = computed(
  () => selected.value !== "smart" && isSqlCopyExtractor(selected.value),
);
const sqlNeedsTable = computed(
  () =>
    sqlSelected.value &&
    selected.value !== "sql-in-list" &&
    !tableName.value.trim(),
);
const needsPrimaryKey = computed(
  () =>
    selected.value === "sql-updates" ||
    selected.value === "sql-deletes" ||
    selected.value === "where-clause",
);
const hasPrimaryKey = computed(
  () => Boolean(props.input?.columns.some((column) => column.primaryKey)),
);
const canCopy = computed(
  () =>
    Boolean(props.input) &&
    !error.value &&
    !sqlNeedsTable.value &&
    !(needsPrimaryKey.value && !hasPrimaryKey.value),
);

function applySettings() {
  const settings = loadCopyExtractorSettings();
  draft.value = cloneOptions(settings.options);
  tableName.value =
    props.input?.table ?? settings.options.sql.tableName ?? "";
  selected.value =
    props.initialExtractor ??
    (props.mode === "advanced"
      ? resolveCopyExtractor(settings.preference, props.input ?? {
          columns: [],
          selectionKind: "cells",
        })
      : settings.preference);
  error.value = "";
}

watch(
  () => [props.open, props.initialExtractor, props.mode] as const,
  ([open]) => {
    if (open) applySettings();
  },
  { immediate: true },
);

function copy() {
  if (!canCopy.value) {
    error.value = sqlNeedsTable.value
      ? "请填写目标表名后再复制 SQL。"
      : "当前没有可复制的选区，或选区缺少主键信息。";
    return;
  }
  const input = buildInput();
  if (!input) return;
  try {
    emit("copy", buildCopyResult(input));
    emit("close");
  } catch (reason) {
    error.value = String(reason);
  }
}

function save() {
  draft.value.sql.tableName = tableName.value.trim();
  saveCopyExtractorSettings({
    preference: selected.value,
    options: draft.value,
  });
  emit("saved");
  emit("close");
}

function restoreDefaults() {
  draft.value = defaultCopyOptions();
  tableName.value = "";
  selected.value = "smart";
  error.value = "";
}

function selectFormat(id: CopyPreference) {
  selected.value = id;
  error.value = "";
}

const separatorDisabled = computed(
  () =>
    selected.value === "tsv" ||
    selected.value === "tsv-with-headers" ||
    selected.value === "raw",
);
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal copy-extractor-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="复制数据提取器"
    >
      <header class="modal-header">
        <div>
          <h2>
            {{
              mode === "configure" ? "配置数据提取器" : "高级复制"
            }}
          </h2>
          <p>
            只处理当前选区，不查询数据库、不写历史；SQL 只生成文本，不执行
          </p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>

      <div class="copy-extractor-body">
        <div class="copy-extractor-formats" role="group" aria-label="复制格式">
          <button
            class="copy-format-item"
            :class="{ active: selected === 'smart' }"
            :aria-pressed="selected === 'smart'"
            @click="selectFormat('smart')"
          >
            智能（按选区自动）
          </button>
          <button
            v-for="id in COPY_EXTRACTOR_IDS"
            :key="id"
            class="copy-format-item"
            :class="{ active: selected === id }"
            :aria-pressed="selected === id"
            @click="selectFormat(id)"
          >
            {{ copyExtractorLabel(id) }}
          </button>
        </div>

        <div class="copy-extractor-options">
          <div v-if="sqlSelected" class="copy-options-section">
            <strong>SQL 选项</strong>
            <label>
              目标表名
              <input
                v-model="tableName"
                placeholder="例如 orders 或 schema.orders"
                spellcheck="false"
              />
            </label>
            <p v-if="input?.columns.some((column) => column.autoIncrement)" class="hint">
              自增列默认不写入 INSERT；UPDATE / DELETE 仅在存在主键时可用。
            </p>
            <label class="checkbox-row">
              <input v-model="draft.sql.includePrimaryKeys" type="checkbox" />
              INSERT 包含主键列
            </label>
            <label class="checkbox-row">
              <input v-model="draft.sql.quoteIdentifiers" type="checkbox" />
              按方言引用标识符
            </label>
            <p v-if="needsPrimaryKey && !hasPrimaryKey" class="data-message warning">
              当前选区没有主键信息，无法生成 UPDATE / DELETE / WHERE。
              请从表数据打开后复制，或改用 INSERT。
            </p>
          </div>

          <div
            v-if="
              selected === 'raw' ||
              selected === 'tsv' ||
              selected === 'tsv-with-headers' ||
              selected === 'csv' ||
              selected === 'csv-with-headers' ||
              selected === 'one-row'
            "
            class="copy-options-section"
          >
            <strong>分隔与值</strong>
            <label>
              列分隔符
              <input
                v-model="draft.dsv.columnSeparator"
                :disabled="separatorDisabled"
                spellcheck="false"
              />
            </label>
            <label>
              行分隔符
              <input v-model="draft.dsv.rowSeparator" spellcheck="false" />
            </label>
            <label>
              NULL 文本
              <input v-model="draft.dsv.nullText" placeholder="例如 NULL 或空" />
            </label>
            <label>
              引号策略
              <select v-model="draft.dsv.quotePolicy">
                <option value="minimal">按需（含分隔符时）</option>
                <option value="always">始终引用</option>
                <option value="never">从不引用</option>
              </select>
            </label>
            <label
              v-if="
                selected === 'tsv-with-headers' ||
                selected === 'csv-with-headers'
              "
            >
              表头大小写
              <select v-model="draft.dsv.headerCase">
                <option value="preserve">保持原样</option>
                <option value="upper">大写</option>
                <option value="lower">小写</option>
              </select>
            </label>
            <label class="checkbox-row">
              <input v-model="draft.dsv.escapeFormulas" type="checkbox" />
              为可执行公式的文本加前缀（Excel 防护）
            </label>
          </div>

          <div
            v-if="selected === 'json' || selected === 'json-lines'"
            class="copy-options-section"
          >
            <strong>JSON 选项</strong>
            <label class="checkbox-row">
              <input v-model="draft.json.pretty" type="checkbox" />
              缩进格式化（JSON Lines 始终单行）
            </label>
            <label class="checkbox-row">
              <input v-model="draft.json.valuesOnly" type="checkbox" />
              单列时只输出值数组
            </label>
          </div>

          <div
            v-if="selected === 'dbunit'"
            class="copy-options-section"
          >
            <strong>DbUnit 选项</strong>
            <label>
              表名
              <input v-model="draft.dbunit.tableName" spellcheck="false" />
            </label>
            <label>
              NULL 标记
              <input v-model="draft.dbunit.nullMarker" spellcheck="false" />
            </label>
          </div>

          <div v-if="selected === 'php'" class="copy-options-section">
            <strong>PHP 选项</strong>
            <label>
              变量名
              <input v-model="draft.php.variableName" spellcheck="false" />
            </label>
            <label class="checkbox-row">
              <input v-model="draft.php.shortArray" type="checkbox" />
              使用短数组语法
            </label>
          </div>

          <div class="copy-preview-block">
            <header>
              <strong>预览</strong>
              <span class="hint">
                前 {{ COPY_PREVIEW_MAX_ROWS }} 行{{
                  previewTruncated ? "（预览已截断）" : ""
                }}
              </span>
            </header>
            <pre>{{ previewText }}</pre>
          </div>

          <p v-if="error" class="data-message warning">{{ error }}</p>
        </div>
      </div>

      <footer class="modal-footer">
        <button class="button ghost" @click="restoreDefaults">恢复默认</button>
        <div class="spacer"></div>
        <button class="button ghost" @click="emit('close')">取消</button>
        <button
          v-if="mode === 'configure'"
          class="button primary"
          @click="save"
        >
          保存
        </button>
        <button
          v-else
          class="button primary"
          :disabled="!canCopy"
          :title="
            sqlNeedsTable
              ? '请填写目标表名'
              : !canCopy
                ? '当前没有可复制的选区'
                : '复制到剪贴板'
          "
          @click="copy"
        >
          复制
        </button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.copy-extractor-dialog {
  width: min(1040px, calc(100vw - 48px));
  max-height: calc(100vh - 60px);
}

.copy-extractor-body {
  display: grid;
  grid-template-columns: 220px minmax(0, 1fr);
  gap: 12px;
  min-height: 420px;
  overflow: hidden;
}

.copy-extractor-formats {
  display: flex;
  flex-direction: column;
  gap: 3px;
  padding-right: 10px;
  overflow: auto;
  border-right: 1px solid var(--border-subtle);
}

.copy-format-item {
  min-height: 27px;
  padding: 4px 9px;
  border: 1px solid transparent;
  border-radius: 5px;
  background: transparent;
  color: var(--text-secondary);
  font-size: 11px;
  text-align: left;
}

.copy-format-item:hover {
  background: var(--hover);
}

.copy-format-item.active {
  border-color: var(--border-strong);
  background: var(--accent-soft);
  color: var(--accent);
}

.copy-extractor-options {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 10px;
  overflow: auto;
  padding-right: 4px;
}

.copy-options-section {
  display: flex;
  flex-direction: column;
  gap: 7px;
  padding: 10px;
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  background: var(--surface-well);
}

.copy-options-section > strong {
  color: var(--text);
  font-size: 11px;
}

.copy-options-section > label {
  display: flex;
  flex-direction: column;
  gap: 3px;
  color: var(--muted);
  font-size: 10px;
}

.copy-options-section > label.checkbox-row {
  flex-direction: row;
  align-items: center;
  gap: 6px;
}

.copy-preview-block {
  display: flex;
  min-height: 120px;
  flex-direction: column;
  gap: 5px;
}

.copy-preview-block > header {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--muted);
  font-size: 10px;
}

.copy-preview-block pre {
  max-height: 250px;
  min-height: 100px;
  margin: 0;
  padding: 8px;
  overflow: auto;
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  background: var(--surface-well);
  color: var(--text-secondary);
  font-family: var(--font-mono);
  font-size: 10px;
  white-space: pre-wrap;
  word-break: break-all;
}
</style>
