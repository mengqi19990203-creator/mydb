<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import { writeClipboard } from "../lib/clipboard";
import {
  DEFAULT_FORMAT_OPTIONS,
  formatSqlText,
  loadFormatOptions,
  parseFormatConfig,
  saveFormatOptions,
  serializeFormatConfig,
  type SqlFormatDialect,
  type SqlFormatOptions,
} from "../lib/sql-format";

const props = defineProps<{
  open: boolean;
}>();

const emit = defineEmits<{
  close: [];
  saved: [];
}>();

const SAMPLE_SQL = `select u.id, u.name, count(o.id) as orders, sum(o.amount) as total
from users u left join orders o on o.user_id = u.id
where u.status = 'active' and (o.amount > 100 or o.amount is null)
group by u.id, u.name having count(o.id) > 0
order by orders desc;

select * from audit_log where created_at < now() and action = 'login';`;

const mode = ref<"form" | "json">("form");
const options = ref<SqlFormatOptions>({ ...DEFAULT_FORMAT_OPTIONS });
const jsonText = ref("");
const previewInput = ref(SAMPLE_SQL);
const previewDialect = ref<SqlFormatDialect>("sql");
const previewOutput = ref("");
const previewError = ref("");
const previewLoading = ref(false);
const busy = ref(false);
const error = ref("");
const message = ref("");
let previewTimer = 0;
let previewSequence = 0;
let messageTimer = 0;

const dialectOptions: Array<{ value: SqlFormatDialect; label: string }> = [
  { value: "sql", label: "通用 SQL" },
  { value: "mysql", label: "MySQL" },
  { value: "postgresql", label: "PostgreSQL" },
  { value: "sqlite", label: "SQLite" },
];

function flash(text: string) {
  message.value = text;
  window.clearTimeout(messageTimer);
  messageTimer = window.setTimeout(() => {
    message.value = "";
  }, 1800);
}

function optionsForPreview(): SqlFormatOptions | null {
  if (mode.value === "form") return options.value;
  try {
    return parseFormatConfig(jsonText.value);
  } catch (reason) {
    previewError.value = String(reason);
    return null;
  }
}

async function runPreview() {
  const next = optionsForPreview();
  if (!next) return;
  const sequence = ++previewSequence;
  previewLoading.value = true;
  try {
    const formatted = await formatSqlText(
      previewInput.value,
      previewDialect.value,
      next,
    );
    if (sequence !== previewSequence) return;
    previewOutput.value = formatted;
    previewError.value = "";
  } catch (reason) {
    if (sequence !== previewSequence) return;
    // Keep the last successful output; only show the new error.
    previewError.value = String(reason);
  } finally {
    if (sequence === previewSequence) previewLoading.value = false;
  }
}

function schedulePreview() {
  window.clearTimeout(previewTimer);
  previewTimer = window.setTimeout(() => {
    void runPreview();
  }, 260);
}

function setMode(next: "form" | "json") {
  if (next === mode.value) return;
  error.value = "";
  if (next === "json") {
    jsonText.value = serializeFormatConfig(options.value);
    mode.value = "json";
    schedulePreview();
    return;
  }
  try {
    options.value = parseFormatConfig(jsonText.value);
    mode.value = "form";
    schedulePreview();
  } catch (reason) {
    error.value = String(reason);
  }
}

function reset() {
  options.value = { ...DEFAULT_FORMAT_OPTIONS };
  jsonText.value = serializeFormatConfig(options.value);
  previewError.value = "";
  flash("已恢复默认配置");
  schedulePreview();
}

function importConfig() {
  void (async () => {
    try {
      const selected = await openDialog({
        multiple: false,
        filters: [{ name: "JSON 配置", extensions: ["json"] }],
      });
      if (typeof selected !== "string") return;
      const text = await api.readTextFile(selected);
      const parsed = parseFormatConfig(text);
      options.value = parsed;
      jsonText.value = serializeFormatConfig(parsed);
      mode.value = "form";
      error.value = "";
      flash("已导入格式化配置");
      schedulePreview();
    } catch (reason) {
      error.value = String(reason);
    }
  })();
}

function exportConfig() {
  void (async () => {
    try {
      const parsed =
        mode.value === "json"
          ? parseFormatConfig(jsonText.value)
          : options.value;
      const path = await saveDialog({
        defaultPath: "mydb-sql-format.json",
        filters: [{ name: "JSON 配置", extensions: ["json"] }],
      });
      if (typeof path !== "string") return;
      busy.value = true;
      await api.writeTextFile(path, serializeFormatConfig(parsed));
      flash(`已导出到 ${path}`);
    } catch (reason) {
      error.value = String(reason);
    } finally {
      busy.value = false;
    }
  })();
}

async function copyConfig() {
  try {
    const text =
      mode.value === "json"
        ? jsonText.value
        : serializeFormatConfig(options.value);
    await writeClipboard(text);
    flash("已复制 JSON");
  } catch (reason) {
    error.value = String(reason);
  }
}

function save() {
  try {
    if (mode.value === "json") {
      options.value = parseFormatConfig(jsonText.value);
    }
    saveFormatOptions(options.value);
    emit("saved");
    emit("close");
  } catch (reason) {
    error.value = String(reason);
  }
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open) return;
  if (event.key === "Escape") {
    event.preventDefault();
    emit("close");
  }
}

watch(
  () => props.open,
  (open) => {
    if (!open) {
      window.clearTimeout(previewTimer);
      document.removeEventListener("keydown", onKeydown, true);
      return;
    }
    options.value = loadFormatOptions();
    jsonText.value = serializeFormatConfig(options.value);
    mode.value = "form";
    previewInput.value = SAMPLE_SQL;
    previewDialect.value = "sql";
    previewOutput.value = "";
    previewError.value = "";
    error.value = "";
    message.value = "";
    document.addEventListener("keydown", onKeydown, true);
    schedulePreview();
  },
  { immediate: true },
);

watch(
  [options, previewInput, previewDialect, mode],
  () => {
    if (props.open) schedulePreview();
  },
  { deep: true },
);

watch(jsonText, () => {
  if (props.open && mode.value === "json") schedulePreview();
});

onBeforeUnmount(() => {
  window.clearTimeout(previewTimer);
  window.clearTimeout(messageTimer);
  document.removeEventListener("keydown", onKeydown, true);
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal sql-format-dialog"
      role="dialog"
      aria-modal="true"
      aria-label="SQL 格式化设置"
    >
      <header class="modal-header">
        <div>
          <h2>SQL 格式化设置</h2>
          <p>
            只影响本机编辑器的格式化 / 压缩行为；预览不会执行 SQL、不写历史
          </p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>

      <div class="sql-format-body">
        <div class="sql-format-toolbar">
          <div class="segmented">
            <button
              class="segment"
              :class="{ active: mode === 'form' }"
              @click="setMode('form')"
            >
              表单
            </button>
            <button
              class="segment"
              :class="{ active: mode === 'json' }"
              @click="setMode('json')"
            >
              JSON
            </button>
          </div>
          <span class="spacer"></span>
          <button class="button ghost compact" @click="importConfig">
            导入配置
          </button>
          <button class="button ghost compact" @click="exportConfig">
            导出配置
          </button>
          <button class="button ghost compact" @click="copyConfig">
            复制 JSON
          </button>
        </div>

        <div v-if="mode === 'form'" class="sql-format-form">
          <section class="sql-format-section">
            <h3>大小写</h3>
            <div class="sql-format-grid">
              <label>
                关键字
                <select v-model="options.keywordCase">
                  <option value="upper">大写（SELECT）</option>
                  <option value="lower">小写（select）</option>
                  <option value="preserve">保持原样</option>
                </select>
              </label>
              <label>
                函数
                <select v-model="options.functionCase">
                  <option value="upper">大写</option>
                  <option value="lower">小写</option>
                  <option value="preserve">保持原样</option>
                </select>
              </label>
              <label>
                数据类型
                <select v-model="options.dataTypeCase">
                  <option value="upper">大写</option>
                  <option value="lower">小写</option>
                  <option value="preserve">保持原样</option>
                </select>
              </label>
              <label>
                标识符
                <select v-model="options.identifierCase">
                  <option value="upper">大写</option>
                  <option value="lower">小写</option>
                  <option value="preserve">保持原样</option>
                </select>
              </label>
            </div>
          </section>

          <section class="sql-format-section">
            <h3>缩进</h3>
            <div class="sql-format-grid">
              <label>
                缩进宽度
                <select v-model.number="options.tabWidth">
                  <option :value="2">2</option>
                  <option :value="4">4</option>
                  <option :value="8">8</option>
                </select>
              </label>
              <label>
                缩进风格
                <select v-model="options.indentStyle">
                  <option value="standard">标准</option>
                  <option value="tabularLeft">表格左对齐</option>
                  <option value="tabularRight">表格右对齐</option>
                </select>
              </label>
              <label class="checkbox-row">
                <input v-model="options.useTabs" type="checkbox" />
                使用制表符
              </label>
            </div>
          </section>

          <section class="sql-format-section">
            <h3>布局</h3>
            <div class="sql-format-grid">
              <label>
                逻辑运算符换行
                <select v-model="options.logicalOperatorNewline">
                  <option value="before">换行前置（AND）</option>
                  <option value="after">换行后置</option>
                </select>
              </label>
              <label>
                表达式宽度
                <input
                  v-model.number="options.expressionWidth"
                  type="number"
                  min="20"
                  max="200"
                />
              </label>
              <label>
                语句间空行
                <select v-model.number="options.linesBetweenQueries">
                  <option :value="0">0 行</option>
                  <option :value="1">1 行</option>
                  <option :value="2">2 行</option>
                </select>
              </label>
            </div>
            <div class="sql-format-checks">
              <label class="checkbox-row">
                <input v-model="options.denseOperators" type="checkbox" />
                密集运算符
              </label>
              <label class="checkbox-row">
                <input
                  v-model="options.newlineBeforeSemicolon"
                  type="checkbox"
                />
                分号前换行
              </label>
              <label class="checkbox-row">
                <input v-model="options.preserveComments" type="checkbox" />
                保留注释
              </label>
              <label class="checkbox-row">
                <input v-model="options.formatOnSave" type="checkbox" />
                保存 SQL 文件时自动格式化
              </label>
            </div>
            <p class="hint">
              逗号位置、列表对齐、FROM 布局与自定义规则当前版本尚未支持；
              使用 sql-formatter 内置布局。过程体、DELIMITER 与超过 100 KB
              的文本会拒绝格式化。
            </p>
          </section>
        </div>

        <div v-else class="sql-format-json">
          <p class="hint">
            可直接编辑完整配置 JSON；切回表单或保存时会校验版本与字段。
          </p>
          <textarea v-model="jsonText" spellcheck="false"></textarea>
        </div>

        <section class="sql-format-preview">
          <header>
            <strong>格式化预览</strong>
            <label class="sql-format-dialect">
              方言
              <select v-model="previewDialect">
                <option
                  v-for="item in dialectOptions"
                  :key="item.value"
                  :value="item.value"
                >
                  {{ item.label }}
                </option>
              </select>
            </label>
            <span v-if="previewLoading" class="hint">正在格式化…</span>
          </header>
          <div class="sql-format-preview-grid">
            <label>
              示例 SQL
              <textarea
                v-model="previewInput"
                spellcheck="false"
                rows="8"
              ></textarea>
            </label>
            <div class="sql-format-output">
              <span>格式化结果</span>
              <pre>{{ previewOutput || "（等待格式化）" }}</pre>
            </div>
          </div>
          <p v-if="previewError" class="data-message warning">
            {{ previewError }}（保留上一次成功结果）
          </p>
        </section>

        <p v-if="error" class="message error">{{ error }}</p>
        <p v-if="message" class="message success">{{ message }}</p>
      </div>

      <footer class="modal-footer">
        <button class="button ghost" @click="reset">恢复默认</button>
        <div class="spacer"></div>
        <button class="button ghost" @click="emit('close')">取消</button>
        <button class="button primary" :disabled="busy" @click="save">
          保存设置
        </button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.sql-format-dialog {
  width: min(1120px, calc(100vw - 56px));
  max-height: calc(100vh - 56px);
  display: flex;
  flex-direction: column;
}

.sql-format-body {
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
  gap: 12px;
  overflow: auto;
  padding: 0 20px 12px;
}

.sql-format-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.sql-format-form {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.sql-format-section {
  display: flex;
  flex-direction: column;
  gap: 7px;
  padding: 10px 12px;
  border: 1px solid var(--border-subtle);
  border-radius: 7px;
  background: var(--surface-well);
}

.sql-format-section h3 {
  margin: 0;
  color: var(--text);
  font-size: 11px;
  font-weight: 600;
}

.sql-format-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  gap: 8px 12px;
}

.sql-format-grid label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  color: var(--muted);
  font-size: 10px;
}

.sql-format-checks {
  display: flex;
  flex-wrap: wrap;
  gap: 8px 16px;
}

.sql-format-checks .checkbox-row {
  color: var(--text-secondary);
  font-size: 11px;
}

.sql-format-json textarea {
  width: 100%;
  min-height: 300px;
  max-height: 46vh;
  resize: vertical;
  font-family: var(--font-mono);
  font-size: 11px;
}

.sql-format-preview {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 2px;
}

.sql-format-preview > header {
  display: flex;
  align-items: center;
  gap: 12px;
  color: var(--muted);
  font-size: 10px;
}

.sql-format-dialect {
  display: flex;
  align-items: center;
  gap: 5px;
}

.sql-format-dialect select {
  min-height: 25px;
  width: auto;
  padding: 0 6px;
}

.sql-format-preview-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px;
}

.sql-format-preview-grid > label,
.sql-format-output {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 4px;
  color: var(--muted);
  font-size: 10px;
}

.sql-format-preview-grid textarea {
  min-height: 180px;
  resize: vertical;
  font-family: var(--font-mono);
  font-size: 11px;
}

.sql-format-output pre {
  min-height: 180px;
  max-height: 300px;
  margin: 0;
  overflow: auto;
  padding: 9px 10px;
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  background: var(--surface-well);
  color: var(--text-secondary);
  font-family: var(--font-mono);
  font-size: 11px;
  white-space: pre-wrap;
  word-break: break-word;
}
</style>
