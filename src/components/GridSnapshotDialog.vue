<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import Icon from "./Icon.vue";
import {
  MAX_SNAPSHOT_ROWS,
  copyPngDataUrlToClipboard,
  renderGridSnapshotHtml,
  sanitizeSnapshotFileName,
  savePngDataUrlToFile,
  snapshotElementToPng,
  type GridSnapshotAppearance,
  type GridSnapshotSource,
} from "../lib/grid-snapshot";

const props = defineProps<{
  open: boolean;
  source: GridSnapshotSource | null;
  tabTitle: string;
}>();

const emit = defineEmits<{
  close: [];
  copied: [];
  saved: [path?: string];
}>();

const appearance = ref<GridSnapshotAppearance>("dark");
const title = ref("");
const showTrafficLights = ref(true);
const showFieldNames = ref(true);
const showRowNumbers = ref(true);
const wrapCells = ref(false);
const transpose = ref(false);
const stripedRows = ref(true);
const compact = ref(false);
const preview = ref<HTMLElement | null>(null);
const working = ref<"copy" | "save" | null>(null);
const error = ref("");
const notice = ref("");

const rowCount = computed(() => props.source?.rows.length ?? 0);
const columnCount = computed(() => props.source?.columns.length ?? 0);
const tooManyRows = computed(() => rowCount.value > MAX_SNAPSHOT_ROWS);
const largeWarning = computed(
  () => rowCount.value > 500 && !tooManyRows.value,
);

const previewHtml = computed(() => {
  if (!props.source) return "";
  return renderGridSnapshotHtml(props.source, {
    appearance: appearance.value,
    showTrafficLights: showTrafficLights.value,
    showFieldNames: showFieldNames.value,
    showRowNumbers: showRowNumbers.value,
    wrapCells: wrapCells.value,
    transpose: transpose.value,
    stripedRows: stripedRows.value,
    compact: compact.value,
    fieldNameLabel: "字段",
  });
});

const actionsDisabled = computed(
  () =>
    !props.source ||
    !rowCount.value ||
    tooManyRows.value ||
    Boolean(working.value),
);

function reset() {
  appearance.value =
    document.documentElement.dataset.theme === "light" ? "light" : "dark";
  title.value = props.tabTitle;
  showTrafficLights.value = true;
  showFieldNames.value = true;
  showRowNumbers.value = true;
  wrapCells.value = false;
  transpose.value = false;
  stripedRows.value = true;
  compact.value = false;
  error.value = "";
  notice.value = "";
  working.value = null;
}

function close() {
  if (working.value) return;
  emit("close");
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    close();
  }
}

function timestamp(): string {
  const now = new Date();
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
}

function filename(): string {
  const base =
    sanitizeSnapshotFileName(title.value.trim() || props.tabTitle) ||
    "grid-snapshot";
  return `${base}-${timestamp()}.png`;
}

async function generatePng(): Promise<string> {
  await nextTick();
  const element = preview.value?.querySelector<HTMLElement>(
    ".mydb-grid-snapshot",
  );
  if (!element) throw new Error("快照预览尚未生成");
  return snapshotElementToPng(element);
}

async function copyImage() {
  if (actionsDisabled.value) return;
  error.value = "";
  notice.value = "";
  working.value = "copy";
  try {
    const dataUrl = await generatePng();
    await copyPngDataUrlToClipboard(dataUrl);
    notice.value = "已复制 PNG 到剪贴板";
    emit("copied");
  } catch (reason) {
    error.value = String(reason);
  } finally {
    working.value = null;
  }
}

async function saveImage() {
  if (actionsDisabled.value) return;
  error.value = "";
  notice.value = "";
  working.value = "save";
  try {
    const dataUrl = await generatePng();
    const saved = await savePngDataUrlToFile(dataUrl, filename());
    if (saved) {
      notice.value = "已保存 PNG";
      emit("saved");
    }
  } catch (reason) {
    error.value = String(reason);
  } finally {
    working.value = null;
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      reset();
      document.addEventListener("keydown", onKeydown, true);
    } else {
      document.removeEventListener("keydown", onKeydown, true);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown, true);
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="close">
    <div
      class="modal confirm-modal prompt-modal export-modal grid-snapshot-modal"
      role="dialog"
      aria-modal="true"
      aria-label="结果快照"
    >
      <h2>结果快照</h2>

      <p class="result-export-summary">
        当前视图：{{ rowCount }} 行 · {{ columnCount }} 列（可见列，按当前筛选
        / 排序）
      </p>
      <p v-if="largeWarning" class="result-export-warning">
        行数较多（{{ rowCount }} 行），生成 PNG 可能需要几秒。
      </p>
      <p v-if="tooManyRows" class="result-export-warning">
        结果超过 {{ MAX_SNAPSHOT_ROWS }} 行，请先筛选或缩小结果后再生成快照。
      </p>

      <div class="grid-snapshot-options">
        <div class="export-field">
          <span class="export-label">主题</span>
          <select v-model="appearance">
            <option value="dark">深色</option>
            <option value="light">浅色</option>
          </select>
        </div>
        <div class="export-field">
          <span class="export-label">标题</span>
          <input
            v-model="title"
            type="text"
            placeholder="留空则不显示标题"
            spellcheck="false"
            maxlength="120"
          />
        </div>
        <div class="export-field">
          <span class="export-label">内容</span>
          <div class="grid-snapshot-checks">
            <label class="export-check">
              <input v-model="showFieldNames" type="checkbox" />
              <span>字段名</span>
            </label>
            <label class="export-check">
              <input v-model="showRowNumbers" type="checkbox" />
              <span>行号</span>
            </label>
            <label class="export-check">
              <input v-model="showTrafficLights" type="checkbox" />
              <span>窗口圆点</span>
            </label>
            <label class="export-check">
              <input v-model="stripedRows" type="checkbox" />
              <span>斑马纹</span>
            </label>
          </div>
        </div>
        <div class="export-field">
          <span class="export-label">布局</span>
          <div class="grid-snapshot-checks">
            <label class="export-check">
              <input v-model="wrapCells" type="checkbox" />
              <span>单元格换行</span>
            </label>
            <label class="export-check">
              <input v-model="transpose" type="checkbox" />
              <span>转置表格</span>
            </label>
            <label class="export-check">
              <input v-model="compact" type="checkbox" />
              <span>紧凑</span>
            </label>
          </div>
        </div>
      </div>

      <div class="grid-snapshot-preview-label">
        <span>预览</span>
        <span class="grid-snapshot-preview-hint">
          仅导出可见列与当前筛选 / 排序，不含字段类型与注释
        </span>
      </div>
      <div ref="preview" class="grid-snapshot-preview">
        <div v-if="previewHtml" class="grid-snapshot-preview-inner" v-html="previewHtml"></div>
        <p v-else class="grid-snapshot-empty">没有可快照的结果</p>
      </div>

      <p v-if="notice" class="grid-snapshot-notice" role="status">
        <Icon name="check" :size="13" />
        {{ notice }}
      </p>
      <p v-if="error" class="message error">{{ error }}</p>

      <div class="confirm-actions">
        <button class="button ghost" :disabled="Boolean(working)" @click="close">
          取消
        </button>
        <button
          class="button ghost"
          :disabled="actionsDisabled"
          :title="actionsDisabled ? '没有可生成的快照' : '复制 PNG 图片到剪贴板'"
          @click="copyImage"
        >
          {{ working === "copy" ? "生成中…" : "复制图片" }}
        </button>
        <button
          class="button primary"
          :disabled="actionsDisabled"
          :title="actionsDisabled ? '没有可生成的快照' : '选择位置保存 PNG'"
          @click="saveImage"
        >
          {{ working === "save" ? "生成中…" : "保存 PNG…" }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.grid-snapshot-modal {
  width: min(860px, calc(100vw - 48px));
}

.grid-snapshot-options {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.grid-snapshot-checks {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 14px;
}

.grid-snapshot-preview-label {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin-top: 14px;
  color: var(--muted);
  font-size: 11px;
  font-weight: 600;
}

.grid-snapshot-preview-hint {
  color: var(--faint);
  font-size: 10px;
  font-weight: 400;
}

.grid-snapshot-preview {
  max-height: 46vh;
  margin-top: 6px;
  padding: 14px;
  overflow: auto;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--bg);
}

.grid-snapshot-preview-inner {
  width: max-content;
  min-width: 100%;
}

.grid-snapshot-empty {
  margin: 0;
  color: var(--faint);
  font-size: 12px;
  text-align: center;
}

.grid-snapshot-notice {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 10px 0 0;
  color: var(--accent);
  font-size: 12px;
}
</style>
