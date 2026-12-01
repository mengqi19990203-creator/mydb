<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import ConfirmDialog from "./ConfirmDialog.vue";
import FilterBuilderDialog from "./FilterBuilderDialog.vue";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import { writeClipboard } from "../lib/clipboard";
import type { ColumnInfo, ConditionalUpdateRequest, Driver } from "../lib/types";

const props = defineProps<{
  open: boolean;
  connectionId: string;
  connectionLabel?: string;
  table: string;
  database?: string;
  schema?: string | null;
  databaseLabel?: string;
  driver: Driver;
  columns: ColumnInfo[];
  currentWhere?: string;
  readOnly?: boolean;
}>();

const emit = defineEmits<{
  close: [];
  applied: [affected: number];
}>();

type Scope = "current" | "builder" | "manual";

const columnName = ref("");
const value = ref("");
const useNull = ref(false);
const scope = ref<Scope>("manual");
const builderWhere = ref("");
const manualWhere = ref("");
const filterBuilderOpen = ref(false);
const preview = ref<{ count: number; sql: string } | null>(null);
const previewKey = ref("");
const previewing = ref(false);
const applying = ref(false);
const error = ref("");
const sqlOpen = ref(false);
const confirmOpen = ref(false);
const copied = ref(false);
const columnSelect = ref<HTMLSelectElement | null>(null);
let copiedTimer = 0;

function isBinaryType(type: string): boolean {
  return /(^|[^A-Z])(BLOB|BINARY|VARBINARY|BYTEA|BIT|IMAGE|RAW)([^A-Z]|$)/i.test(
    type,
  );
}

function isBooleanType(type: string): boolean {
  const upper = type.trim().toUpperCase();
  return (
    upper.includes("BOOL") ||
    upper === "BIT" ||
    /^TINYINT\s*\(\s*1\s*\)/.test(upper)
  );
}

function isNumericType(type: string): boolean {
  return /^(TINYINT|SMALLINT|MEDIUMINT|INT|INTEGER|BIGINT|DECIMAL|NUMERIC|FLOAT|DOUBLE|REAL|SERIAL|SMALLSERIAL|BIGSERIAL|MONEY|NUMBER|FIXED)\b/i.test(
    type.trim(),
  );
}

const editableColumns = computed(() =>
  props.columns.filter(
    (column) =>
      !column.primaryKey &&
      !column.autoIncrement &&
      !isBinaryType(column.dataType),
  ),
);

const selectedColumn = computed(() =>
  editableColumns.value.find((column) => column.name === columnName.value),
);

const effectiveWhere = computed(() => {
  if (scope.value === "current") return (props.currentWhere ?? "").trim();
  if (scope.value === "builder") return builderWhere.value.trim();
  return manualWhere.value.trim();
});

const hasCurrentWhere = computed(() => Boolean((props.currentWhere ?? "").trim()));

interface ParsedValue {
  value: unknown;
  error: string;
}

function parseValue(): ParsedValue {
  if (useNull.value) return { value: null, error: "" };
  const column = selectedColumn.value;
  if (!column) return { value: null, error: "请选择要修改的字段" };
  const raw = value.value;
  const trimmed = raw.trim();
  if (isBooleanType(column.dataType)) {
    const lower = trimmed.toLowerCase();
    if (lower === "true" || lower === "1") return { value: true, error: "" };
    if (lower === "false" || lower === "0") return { value: false, error: "" };
    if (isNumericType(column.dataType) && trimmed) {
      const number = Number(trimmed);
      if (Number.isFinite(number)) return { value: number, error: "" };
    }
    return { value: null, error: "布尔字段只接受 true / false / 1 / 0" };
  }
  if (isNumericType(column.dataType)) {
    if (!trimmed) return { value: null, error: "请输入数字" };
    const number = Number(trimmed);
    if (!Number.isFinite(number)) {
      return { value: null, error: "值不是有效数字" };
    }
    return { value: number, error: "" };
  }
  return { value: raw, error: "" };
}

const valueError = computed(() => parseValue().error);

const currentKey = computed(() =>
  JSON.stringify({
    column: columnName.value,
    value: parseValue().value ?? null,
    useNull: useNull.value,
    where: effectiveWhere.value,
  }),
);

const stale = computed(
  () => Boolean(preview.value) && previewKey.value !== currentKey.value,
);

const alwaysTrue = computed(() => {
  const normalized = effectiveWhere.value
    .replace(/\s+/g, "")
    .replace(/^\(+|\)+$/g, "")
    .toLowerCase();
  return normalized === "1=1" || normalized === "0=0" || normalized === "true";
});

const canPreview = computed(
  () =>
    !previewing.value &&
    !valueError.value &&
    Boolean(selectedColumn.value) &&
    Boolean(effectiveWhere.value),
);

const canApply = computed(
  () => Boolean(preview.value) && !stale.value && !applying.value,
);

const valueSummary = computed(() => {
  if (useNull.value) return "NULL";
  if (value.value === "") return "（空字符串）";
  return value.value.length > 80
    ? `${value.value.slice(0, 80)}…`
    : value.value;
});

const confirmDetail = computed(() => {
  const lines = [
    `连接：${props.connectionLabel || "当前连接"}`,
    `表：${props.databaseLabel ? `${props.databaseLabel} · ` : ""}${props.table}`,
    `字段：${columnName.value}`,
    `新值：${valueSummary.value}`,
    `影响行数：${preview.value?.count ?? 0}`,
    `WHERE：${effectiveWhere.value}`,
  ];
  return lines.join("\n");
});

const confirmMessage = computed(() => {
  const count = preview.value?.count ?? 0;
  if (alwaysTrue.value) {
    return `条件是恒真式，将更新全表 ${count} 行且无法撤销。`;
  }
  return count > 1000
    ? `将影响 ${count} 行，超过 1000 行，请再次确认条件是否正确。`
    : `将影响 ${count} 行，更新后无法撤销。`;
});

const confirmText = computed(() => {
  const count = preview.value?.count ?? 0;
  return count > 1000 ? `仍然更新 ${count} 行` : "执行更新";
});

function reset() {
  columnName.value = editableColumns.value[0]?.name ?? "";
  value.value = "";
  useNull.value = false;
  builderWhere.value = "";
  manualWhere.value = "";
  scope.value = hasCurrentWhere.value ? "current" : "manual";
  filterBuilderOpen.value = false;
  preview.value = null;
  previewKey.value = "";
  previewing.value = false;
  error.value = "";
  sqlOpen.value = false;
  confirmOpen.value = false;
  copied.value = false;
  void nextTick(() => columnSelect.value?.focus());
}

watch(
  () => props.open,
  (open) => {
    if (open) reset();
  },
  { immediate: true },
);

function request(parsed: unknown, where: string): ConditionalUpdateRequest {
  return {
    connectionId: props.connectionId,
    table: props.table,
    database: props.database,
    schema: props.schema,
    column: columnName.value,
    value: parsed,
    useNull: useNull.value,
    whereClause: where,
  };
}

async function runPreview() {
  if (!canPreview.value) return;
  const parsed = parseValue();
  if (parsed.error) {
    error.value = parsed.error;
    return;
  }
  previewing.value = true;
  error.value = "";
  try {
    const result = await api.previewConditionalUpdate(
      request(parsed.value, effectiveWhere.value),
    );
    preview.value = { count: result.count, sql: result.sql };
    previewKey.value = currentKey.value;
  } catch (reason) {
    preview.value = null;
    previewKey.value = "";
    error.value = String(reason);
  } finally {
    previewing.value = false;
  }
}

function requestApply() {
  if (!canApply.value) return;
  error.value = "";
  confirmOpen.value = true;
}

async function confirmApply() {
  if (!preview.value) return;
  const parsed = parseValue();
  if (parsed.error) {
    confirmOpen.value = false;
    error.value = parsed.error;
    return;
  }
  applying.value = true;
  error.value = "";
  try {
    const result = await api.applyConditionalUpdate(
      request(parsed.value, effectiveWhere.value),
    );
    confirmOpen.value = false;
    emit("applied", result.affected);
  } catch (reason) {
    confirmOpen.value = false;
    error.value = String(reason);
  } finally {
    applying.value = false;
  }
}

function applyBuilderFilter(filter: string) {
  builderWhere.value = filter;
  scope.value = "builder";
  filterBuilderOpen.value = false;
}

async function copySql() {
  if (!preview.value) return;
  try {
    await writeClipboard(preview.value.sql);
    copied.value = true;
    window.clearTimeout(copiedTimer);
    copiedTimer = window.setTimeout(() => {
      copied.value = false;
    }, 1500);
  } catch (reason) {
    error.value = String(reason);
  }
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open || confirmOpen.value || filterBuilderOpen.value) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    emit("close");
    return;
  }
  if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
    event.preventDefault();
    if (canApply.value) requestApply();
    else void runPreview();
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) document.addEventListener("keydown", onKeydown, true);
    else document.removeEventListener("keydown", onKeydown, true);
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown, true);
  window.clearTimeout(copiedTimer);
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal create-table-modal conditional-update-modal"
      role="dialog"
      aria-modal="true"
      aria-label="条件批量更新"
    >
      <header class="modal-header">
        <div>
          <h2>条件批量更新</h2>
          <p>按 WHERE 条件把一列统一改成同一个值，直接写入数据库</p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>
      <div class="connection-form">
        <div class="conditional-scope">
          <span>连接：{{ connectionLabel || "当前连接" }}</span>
          <span v-if="database">库：{{ database }}</span>
          <span v-if="schema">模式：{{ schema }}</span>
          <span>表：{{ databaseLabel ? `${databaseLabel} · ` : "" }}{{ table }}</span>
        </div>

        <div class="form-grid">
          <label class="span-2">
            要修改的字段
            <select ref="columnSelect" v-model="columnName">
              <option
                v-for="column in editableColumns"
                :key="column.name"
                :value="column.name"
              >
                {{ column.name }} · {{ column.dataType }}
              </option>
            </select>
          </label>
          <label class="checkbox-row span-2">
            <input v-model="useNull" type="checkbox" />
            设置为 NULL
          </label>
          <label class="span-2">
            新值
            <input
              v-model="value"
              :disabled="useNull"
              :placeholder="
                useNull
                  ? '将写入 NULL'
                  : isBooleanType(selectedColumn?.dataType ?? '')
                    ? 'true / false / 1 / 0'
                    : isNumericType(selectedColumn?.dataType ?? '')
                      ? '请输入数字'
                      : '留空写入空字符串'
              "
            />
          </label>
        </div>

        <fieldset class="conditional-scope-group">
          <legend>更新范围</legend>
          <label class="radio-row">
            <input
              v-model="scope"
              type="radio"
              value="current"
              :disabled="!hasCurrentWhere"
            />
            当前筛选
            <span v-if="!hasCurrentWhere" class="hint">（当前没有筛选条件）</span>
            <code v-else class="scope-preview">{{ currentWhere }}</code>
          </label>
          <label class="radio-row">
            <input v-model="scope" type="radio" value="builder" />
            条件构造器
            <button
              class="button ghost compact"
              type="button"
              @click="
                scope = 'builder';
                filterBuilderOpen = true;
              "
            >
              编辑条件…
            </button>
          </label>
          <code v-if="scope === 'builder'" class="scope-preview">
            {{ builderWhere || "（尚未生成条件）" }}
          </code>
          <label class="radio-row">
            <input v-model="scope" type="radio" value="manual" />
            手写 WHERE
          </label>
          <textarea
            v-if="scope === 'manual'"
            v-model="manualWhere"
            class="conditional-where"
            rows="3"
            placeholder="例如 status = 'pending' AND created_at &lt; '2026-01-01'"
          ></textarea>
          <p class="draft-hint">
            条件会包在 WHERE (...) 中执行；不允许分号、-- 和 /* */ 注释。
          </p>
        </fieldset>

        <p
          v-if="valueError && value && !useNull"
          class="form-error"
          role="alert"
        >
          {{ valueError }}
        </p>

        <div class="conditional-preview">
          <button
            class="button ghost compact"
            :disabled="!canPreview"
            @click="runPreview"
          >
            <Icon name="target" :size="14" />
            {{ previewing ? "预览中…" : "预览影响行数" }}
          </button>
          <template v-if="preview">
            <span class="conditional-count" :class="{ stale }">
              将影响 {{ preview.count }} 行{{ stale ? "（已过期）" : "" }}
            </span>
            <button class="link-button" @click="sqlOpen = !sqlOpen">
              {{ sqlOpen ? "收起 SQL" : "查看 SQL" }}
            </button>
          </template>
        </div>
        <p v-if="stale" class="draft-hint warning">
          条件、字段或值已变化，必须重新预览影响行数后才能提交。
        </p>
        <p v-if="preview && alwaysTrue" class="form-error" role="alert">
          恒真条件：将更新全表 {{ preview.count }} 行。
        </p>
        <p v-if="preview && preview.count > 1000" class="form-error" role="alert">
          影响行数超过 1000，请再次确认条件是否正确。
        </p>
        <div v-if="sqlOpen && preview" class="conditional-sql">
          <pre>{{ preview.sql }}</pre>
          <button class="button ghost compact" @click="copySql">
            <Icon name="paste" :size="14" />
            {{ copied ? "已复制" : "复制 SQL" }}
          </button>
        </div>

        <p v-if="error" class="form-error" role="alert">{{ error }}</p>
      </div>
      <footer class="modal-footer">
        <div class="spacer"></div>
        <button class="button ghost" :disabled="applying" @click="emit('close')">
          取消
        </button>
        <button
          class="button danger"
          :disabled="!canApply"
          @click="requestApply"
        >
          {{ applying ? "执行中…" : "执行更新" }}
        </button>
      </footer>
    </div>
  </div>

  <FilterBuilderDialog
    :open="filterBuilderOpen"
    :columns="columns"
    :driver="driver"
    @close="filterBuilderOpen = false"
    @apply="applyBuilderFilter"
  />

  <ConfirmDialog
    :open="confirmOpen"
    title="确认条件批量更新"
    :message="confirmMessage"
    :detail="confirmDetail"
    cancel-text="取消"
    :confirm-text="confirmText"
    @cancel="confirmOpen = false"
    @confirm="confirmApply"
  />
</template>

<style scoped>
.conditional-scope {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 14px;
  color: var(--muted);
  font-size: 12px;
  margin-bottom: 4px;
}

.conditional-scope-group {
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  padding: 10px 12px;
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 4px 0;
}

.conditional-scope-group legend {
  padding: 0 4px;
  color: var(--muted);
  font-size: 12px;
}

.radio-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.radio-row input[type="radio"] {
  margin: 0;
}

.scope-preview {
  display: block;
  padding: 6px 8px;
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  background: var(--surface-well);
  color: var(--muted);
  font-family: var(--font-mono);
  font-size: 11px;
  white-space: pre-wrap;
  word-break: break-all;
}

.conditional-where {
  width: 100%;
  resize: vertical;
  font-family: var(--font-mono);
  font-size: 12px;
}

.conditional-preview {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 8px;
}

.conditional-count {
  color: var(--text);
  font-weight: 600;
}

.conditional-count.stale {
  color: var(--faint);
  font-weight: 400;
}

.conditional-sql {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 8px;
}

.conditional-sql pre {
  margin: 0;
  padding: 8px;
  overflow-x: auto;
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  background: var(--surface-well);
  font-family: var(--font-mono);
  font-size: 11px;
  white-space: pre-wrap;
  word-break: break-all;
}

.draft-hint.warning {
  color: var(--warning);
}

.form-error {
  color: var(--danger);
  font-size: 12px;
  margin: 0;
}
</style>
