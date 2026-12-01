<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";

const props = defineProps<{
  open: boolean;
  columnName: string;
  dataType: string;
  nullable: boolean;
  value: unknown;
}>();

const emit = defineEmits<{
  close: [];
  save: [value: unknown];
}>();

const draft = ref("");
const isNull = ref(false);
const error = ref("");

const numeric = computed(() =>
  /^(INT|TINYINT|SMALLINT|MEDIUMINT|BIGINT|DECIMAL|NUMERIC|FLOAT|DOUBLE|REAL|SERIAL|MONEY)/i.test(
    props.dataType,
  ),
);
const boolean = computed(() => /^BOOL/i.test(props.dataType));

function currentIsNull(value: unknown) {
  return value === null || value === undefined;
}

function formatValue(value: unknown): string {
  if (currentIsNull(value)) return "";
  if (typeof value === "string") return value;
  if (typeof value === "object") {
    try {
      return JSON.stringify(value);
    } catch {
      return String(value);
    }
  }
  return String(value);
}

watch(
  () => [props.open, props.value, props.columnName],
  () => {
    if (!props.open) return;
    isNull.value = currentIsNull(props.value);
    draft.value = formatValue(props.value);
    error.value = "";
  },
  { immediate: true },
);

watch(isNull, (value) => {
  if (value) error.value = "";
});

function submit() {
  if (!props.open) return;
  if (isNull.value) {
    if (!props.nullable) {
      error.value = "该字段不允许 NULL";
      return;
    }
    emit("save", null);
    return;
  }
  const text = draft.value;
  if (boolean.value) {
    const normalized = text.trim().toLowerCase();
    if (["true", "1", "t", "yes"].includes(normalized)) {
      emit("save", true);
      return;
    }
    if (["false", "0", "f", "no"].includes(normalized)) {
      emit("save", false);
      return;
    }
    error.value = "布尔字段请填写 true / false 或 1 / 0";
    return;
  }
  if (numeric.value) {
    const trimmed = text.trim();
    if (trimmed === "") {
      if (props.nullable) {
        emit("save", null);
        return;
      }
      error.value = "该字段不允许为空";
      return;
    }
    const parsed = Number(trimmed);
    if (Number.isNaN(parsed)) {
      error.value = "请输入合法数字";
      return;
    }
    emit("save", parsed);
    return;
  }
  if (text === "" && props.nullable) {
    emit("save", null);
    return;
  }
  emit("save", text);
}
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal create-table-modal query-cell-edit-modal"
      role="dialog"
      aria-modal="true"
      aria-label="编辑单元格"
      @keydown.esc="emit('close')"
    >
      <header class="modal-header">
        <div>
          <h2>编辑单元格</h2>
          <p>
            {{ columnName }} · {{ dataType || "未知类型" }} ·
            {{ nullable ? "可空" : "非空" }}
          </p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>
      <div class="connection-form">
        <div class="query-cell-edit-original">
          <span class="query-cell-edit-label">原值</span>
          <code>{{
            currentIsNull(value) ? "NULL" : formatValue(value)
          }}</code>
        </div>
        <label class="field">
          <span>新值</span>
          <textarea
            v-model="draft"
            class="query-cell-edit-input"
            :disabled="isNull"
            rows="3"
            spellcheck="false"
            @keydown.ctrl.enter.prevent="submit"
            @keydown.meta.enter.prevent="submit"
          ></textarea>
        </label>
        <label class="checkbox-row query-cell-edit-null">
          <input
            v-model="isNull"
            type="checkbox"
            :disabled="!nullable"
          />
          <span>设为 NULL</span>
          <span v-if="!nullable" class="hint">该字段不允许 NULL</span>
        </label>
        <p v-if="error" class="hint warning">{{ error }}</p>
        <p v-else class="draft-hint">
          按 ⌘/Ctrl + Enter 保存；修改先进入待提交列表，预览后再写入数据库。
        </p>
      </div>
      <footer class="modal-footer">
        <button class="button ghost" @click="emit('close')">取消</button>
        <div class="spacer"></div>
        <button class="button primary" @click="submit">加入待提交</button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.query-cell-edit-modal {
  width: min(520px, 92vw);
}

.query-cell-edit-original {
  display: flex;
  gap: 10px;
  align-items: baseline;
  padding: 8px 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--surface-2, rgba(255, 255, 255, 0.03));
  overflow-wrap: anywhere;
}

.query-cell-edit-label {
  color: var(--muted);
  font-size: 11px;
  white-space: nowrap;
}

.query-cell-edit-original code {
  font-family: var(--font-mono);
  font-size: 12px;
  white-space: pre-wrap;
}

.query-cell-edit-input {
  width: 100%;
  min-height: 76px;
  resize: vertical;
  font-family: var(--font-mono);
}

.query-cell-edit-null {
  margin-top: 4px;
}
</style>
