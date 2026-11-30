<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import HexViewer from "./HexViewer.vue";
import Icon from "./Icon.vue";
import JsonTree from "./JsonTree.vue";
import * as api from "../lib/api";
import { writeClipboard } from "../lib/clipboard";
import {
  CELL_ENCODINGS,
  bytesToDataUrl,
  bytesToHex,
  decodeBytes,
  formatByteSize,
  hexDumpText,
  htmlPreviewDocument,
  inspectCellBytes,
  inspectCellValue,
  parseHexBytes,
  type CellEncoding,
} from "../lib/cell-detail";

const MAX_PREVIEW_BYTES = 2 * 1024 * 1024;
const MAX_JSON_TREE_CHARS = 1_000_000;
const MAX_SAVE_BYTES = 5 * 1024 * 1024;

const props = defineProps<{
  open: boolean;
  column: string;
  rowLabel?: string;
  dataType?: string;
  value: unknown;
  /// Present for table data rows that can be located by primary key. The
  /// dialog can then fetch raw bytes that were not in the page payload.
  source?: {
    connectionId: string;
    table: string;
    column: string;
    dataType?: string;
    keys: Array<{ column: string; value: unknown }>;
  } | null;
}>();

const emit = defineEmits<{
  close: [];
}>();

type DetailTab = "text" | "json" | "hex" | "image" | "html";

const activeTab = ref<DetailTab>("text");
const encoding = ref<CellEncoding>("utf-8");
const wrap = ref(true);
const jsonSearch = ref("");
const imageError = ref("");
const busy = ref(false);
const rawLoading = ref(false);
const rawBytes = ref<Uint8Array | null>(null);
const rawHex = ref("");
const rawError = ref("");
const error = ref("");
const message = ref("");
let messageTimer = 0;

const info = computed(() =>
  rawBytes.value
    ? inspectCellBytes(rawBytes.value, props.dataType)
    : inspectCellValue(props.value, props.dataType),
);

const isNull = computed(() => info.value.kind === "null");
const sizeBytes = computed(() => {
  if (info.value.bytes) return info.value.bytes.length;
  if (info.value.blobSize !== null) return info.value.blobSize;
  return new TextEncoder().encode(info.value.text).length;
});
const tooLarge = computed(() => sizeBytes.value > MAX_PREVIEW_BYTES);
const charCount = computed(() => info.value.text.length);
const sizeLabel = computed(() => formatByteSize(sizeBytes.value));
const typeLabel = computed(() => props.dataType?.trim() ?? "");
const sourceLabel = computed(() => {
  if (rawBytes.value) return "原始字节";
  if (info.value.blobSize !== null) return "二进制占位";
  if (info.value.bytesSource === "hex") return "Hex 字节";
  if (info.value.bytesSource === "data-uri") return "Data URI";
  if (info.value.bytesSource === "utf8") return "UTF-8 字节";
  return "";
});
const canReadRaw = computed(
  () => Boolean(props.source && props.source.keys.length),
);
const canDownload = computed(
  () => Boolean(rawBytes.value || info.value.bytes || canReadRaw.value),
);

const prettyJson = computed(() => {
  if (!info.value.isJson) return "";
  try {
    return JSON.stringify(info.value.json, null, 2);
  } catch {
    return info.value.text;
  }
});

const decoded = computed(() => {
  if (
    !info.value.bytes ||
    (info.value.bytesSource === "utf8" && encoding.value === "utf-8")
  ) {
    return { text: info.value.text, fallback: false };
  }
  return decodeBytes(info.value.bytes, encoding.value);
});

const displayText = computed(() => {
  if (isNull.value) return "NULL";
  if (info.value.isJson) return prettyJson.value;
  return decoded.value.text;
});

const jsonAvailable = computed(
  () =>
    info.value.isJson &&
    info.value.text.length <= MAX_JSON_TREE_CHARS,
);

const imageSrc = computed(() => {
  if (!info.value.isImage) return "";
  const raw = info.value.text.trim();
  if (raw.startsWith("data:image/")) return raw;
  if (info.value.bytes && info.value.mime?.startsWith("image/")) {
    return bytesToDataUrl(info.value.bytes, info.value.mime);
  }
  return "";
});

const htmlDoc = computed(() =>
  info.value.isHtml ? htmlPreviewDocument(info.value.text) : "",
);

const showEncoding = computed(
  () =>
    info.value.bytesSource === "hex" ||
    info.value.bytesSource === "data-uri",
);

const currentCopyText = computed(() => {
  switch (activeTab.value) {
    case "json":
      return info.value.isJson ? prettyJson.value : displayText.value;
    case "hex":
      return info.value.bytes ? hexDumpText(info.value.bytes) : "";
    case "image":
      return imageSrc.value;
    case "html":
      return info.value.text;
    default:
      return displayText.value;
  }
});

const canCopy = computed(
  () => !isNull.value && !tooLarge.value && Boolean(currentCopyText.value),
);
const canSave = computed(
  () =>
    canCopy.value &&
    activeTab.value !== "image" &&
    currentCopyText.value.length <= MAX_SAVE_BYTES,
);

const notice = computed(() => {
  if (isNull.value) return "该值为 NULL，不能另存为文件。";
  if (rawError.value) return rawError.value;
  if (info.value.kind === "binary-placeholder") {
    return canReadRaw.value
      ? "查询结果只包含二进制的占位文本；可点击「读取原始字节」从表数据获取。"
      : "查询结果只包含二进制的占位文本，无法读取原始字节；如需下载或 Hex 查看，请从表数据打开。";
  }
  if (tooLarge.value) {
    return "内容超过 2 MB，仅提供只读预览；请使用查询导出获取完整内容。";
  }
  if (info.value.isJson && !jsonAvailable.value) {
    return "JSON 内容超过 1 MB，树视图已停用；请在文本视图查看或复制原始 JSON。";
  }
  if (decoded.value.fallback) {
    return "当前环境不支持所选编码，已回退到 UTF-8。";
  }
  if (activeTab.value === "image" && imageError.value) {
    return imageError.value;
  }
  if (activeTab.value === "html") {
    return "HTML 预览已禁用脚本、表单和外链，仅用于查看结构。";
  }
  return "";
});

function flash(text: string) {
  message.value = text;
  window.clearTimeout(messageTimer);
  messageTimer = window.setTimeout(() => {
    message.value = "";
  }, 1500);
}

function defaultTab(): DetailTab {
  if (info.value.isImage && imageSrc.value) return "image";
  if (jsonAvailable.value) return "json";
  if (info.value.isHtml) return "html";
  return "text";
}

async function loadRawBytes() {
  const source = props.source;
  if (!source || rawLoading.value) return;
  rawLoading.value = true;
  rawError.value = "";
  try {
    const hex = await api.readCellHex(
      source.connectionId,
      source.table,
      source.column,
      source.dataType ?? props.dataType ?? "",
      source.keys,
      0,
      2 * 1024 * 1024,
    );
    const bytes = parseHexBytes(`0x${hex}`);
    if (!bytes) throw new Error("服务器返回的字节格式无效");
    rawHex.value = hex;
    rawBytes.value = bytes;
    activeTab.value = info.value.isImage ? "image" : "hex";
    flash(
      `已读取 ${formatByteSize(bytes.length)}${
        bytes.length >= 2 * 1024 * 1024 ? "（前 2 MB）" : ""
      }`,
    );
  } catch (reason) {
    rawError.value = String(reason);
  } finally {
    rawLoading.value = false;
  }
}

function extensionForMime(mime: string | null): string {
  if (mime === "image/png") return "png";
  if (mime === "image/jpeg") return "jpg";
  if (mime === "image/gif") return "gif";
  if (mime === "image/webp") return "webp";
  if (mime === "image/svg+xml") return "svg";
  if (mime === "image/bmp") return "bmp";
  return "bin";
}

async function downloadBytes() {
  if (busy.value) return;
  let hex = rawHex.value;
  let mime = info.value.mime;
  if (props.source) {
    try {
      busy.value = true;
      const fetched = await api.readCellHex(
        props.source.connectionId,
        props.source.table,
        props.source.column,
        props.source.dataType ?? props.dataType ?? "",
        props.source.keys,
        0,
        8 * 1024 * 1024,
      );
      if (fetched) {
        hex = fetched;
        const bytes = parseHexBytes(`0x${fetched}`);
        if (bytes) mime = inspectCellBytes(bytes, props.dataType).mime;
      }
    } catch (reason) {
      busy.value = false;
      if (!hex) {
        error.value = String(reason);
        return;
      }
    }
  } else if (info.value.bytes) {
    hex = bytesToHex(info.value.bytes);
  }
  if (!hex) {
    error.value = "没有可下载的字节";
    busy.value = false;
    return;
  }
  busy.value = true;
  try {
    const extension = extensionForMime(mime);
    const path = await saveDialog({
      defaultPath: `${props.column || "value"}.${extension}`,
      filters: [{ name: "二进制文件", extensions: [extension] }],
    });
    if (typeof path !== "string") return;
    await api.writeBinaryFile(path, hex);
    flash(`已保存二进制到 ${path}`);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

async function copyCurrent() {
  if (!canCopy.value) return;
  try {
    await writeClipboard(currentCopyText.value);
    flash("已复制当前视图");
  } catch {
    flash("复制失败");
  }
}

async function copyFromTree(text: string) {
  try {
    await writeClipboard(text);
    flash("已复制");
  } catch {
    flash("复制失败");
  }
}

async function copyFromHex(text: string) {
  try {
    await writeClipboard(text);
    flash("已复制 Hex 当前页");
  } catch {
    flash("复制失败");
  }
}

function saveExtension(): string {
  if (activeTab.value === "json") return "json";
  if (activeTab.value === "html") return "html";
  return "txt";
}

async function saveAs() {
  if (!canSave.value || busy.value) return;
  const extension = saveExtension();
  const path = await saveDialog({
    defaultPath: `${props.column || "value"}.${extension}`,
    filters: [
      {
        name:
          extension === "json"
            ? "JSON"
            : extension === "html"
              ? "HTML"
              : "文本",
        extensions: [extension],
      },
    ],
  });
  if (typeof path !== "string") return;

  busy.value = true;
  error.value = "";
  try {
    await api.writeTextFile(path, currentCopyText.value);
    flash(`已保存到 ${path}`);
  } catch (reason) {
    error.value = String(reason);
  } finally {
    busy.value = false;
  }
}

function close() {
  if (busy.value) return;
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

watch(
  () => props.open,
  (open) => {
    if (open) {
      encoding.value = "utf-8";
      wrap.value = true;
      jsonSearch.value = "";
      imageError.value = "";
      rawBytes.value = null;
      rawHex.value = "";
      rawError.value = "";
      rawLoading.value = false;
      error.value = "";
      message.value = "";
      activeTab.value = defaultTab();
      document.addEventListener("keydown", onKeydown, true);
    } else {
      document.removeEventListener("keydown", onKeydown, true);
    }
  },
  { immediate: true },
);

watch(
  () => props.value,
  () => {
    if (!props.open) return;
    activeTab.value = defaultTab();
    jsonSearch.value = "";
    imageError.value = "";
    rawBytes.value = null;
    rawHex.value = "";
    rawError.value = "";
    rawLoading.value = false;
  },
);

onBeforeUnmount(() => {
  window.clearTimeout(messageTimer);
  document.removeEventListener("keydown", onKeydown, true);
});
</script>

<template>
  <div v-if="open" class="modal-backdrop value-viewer-backdrop" @click.self="close">
    <div
      class="modal value-viewer"
      role="dialog"
      aria-modal="true"
      :aria-label="`查看值：${column}`"
    >
      <header class="modal-header value-viewer-head">
        <div class="value-viewer-title">
          <h2>{{ column || "值" }}</h2>
          <span v-if="rowLabel" class="value-viewer-row">{{ rowLabel }}</span>
          <span v-if="typeLabel" class="value-viewer-type">{{ typeLabel }}</span>
          <span v-if="sourceLabel" class="value-viewer-type">
            {{ sourceLabel }}
          </span>
          <span class="value-viewer-meta">
            {{ charCount }} 字符 · {{ sizeLabel }}
          </span>
        </div>
        <button class="icon-button" title="关闭" @click="close">
          <Icon name="close" />
        </button>
      </header>

      <div class="value-viewer-toolbar">
        <div class="segmented value-viewer-tabs" role="tablist">
          <button
            class="segment"
            :class="{ active: activeTab === 'text' }"
            role="tab"
            :aria-selected="activeTab === 'text'"
            @click="activeTab = 'text'"
          >
            文本
          </button>
          <button
            v-if="info.isJson"
            class="segment"
            :class="{ active: activeTab === 'json' }"
            :disabled="!jsonAvailable"
            :title="
              jsonAvailable
                ? '树形查看 JSON'
                : 'JSON 超过 1 MB，请使用文本视图'
            "
            role="tab"
            :aria-selected="activeTab === 'json'"
            @click="activeTab = 'json'"
          >
            JSON
          </button>
          <button
            v-if="info.bytes"
            class="segment"
            :class="{ active: activeTab === 'hex' }"
            role="tab"
            :aria-selected="activeTab === 'hex'"
            @click="activeTab = 'hex'"
          >
            Hex
          </button>
          <button
            v-if="imageSrc"
            class="segment"
            :class="{ active: activeTab === 'image' }"
            role="tab"
            :aria-selected="activeTab === 'image'"
            @click="activeTab = 'image'"
          >
            图片
          </button>
          <button
            v-if="info.isHtml"
            class="segment"
            :class="{ active: activeTab === 'html' }"
            role="tab"
            :aria-selected="activeTab === 'html'"
            @click="activeTab = 'html'"
          >
            HTML
          </button>
        </div>

        <template v-if="activeTab === 'text'">
          <label v-if="showEncoding" class="value-viewer-encoding">
            编码
            <select v-model="encoding">
              <option
                v-for="item in CELL_ENCODINGS"
                :key="item.value"
                :value="item.value"
              >
                {{ item.label }}
              </option>
            </select>
          </label>
          <label class="value-viewer-toggle">
            <input v-model="wrap" type="checkbox" />
            <span>自动换行</span>
          </label>
        </template>
        <label v-else-if="activeTab === 'json'" class="value-viewer-search">
          <Icon name="search" :size="12" />
          <input
            v-model="jsonSearch"
            placeholder="搜索键或值…"
            spellcheck="false"
          />
        </label>

        <div class="value-viewer-actions">
          <button
            v-if="canReadRaw && !rawBytes"
            class="button ghost compact"
            :disabled="rawLoading"
            title="按主键从数据库读取该字段的原始字节（最多 2 MB）"
            @click="loadRawBytes"
          >
            <Icon name="download" :size="14" />
            {{ rawLoading ? "读取中…" : "读取原始字节" }}
          </button>
          <button
            v-if="canDownload"
            class="button ghost compact"
            :disabled="busy"
            title="下载原始字节（最多读取 8 MB）"
            @click="downloadBytes"
          >
            <Icon name="download" :size="14" />
            下载字节
          </button>
          <button
            class="button ghost compact"
            :disabled="!canCopy"
            @click="copyCurrent"
          >
            <Icon name="copy" :size="14" />
            复制
          </button>
          <button
            class="button ghost compact"
            :disabled="!canSave || busy"
            :title="
              activeTab === 'image'
                ? '图片预览暂不支持直接保存二进制'
                : '另存为文件'
            "
            @click="saveAs"
          >
            <Icon name="download" :size="14" />
            {{ busy ? "保存中…" : "另存为…" }}
          </button>
        </div>
      </div>

      <p v-if="notice" class="value-viewer-notice">{{ notice }}</p>
      <p v-if="error" class="message error">{{ error }}</p>

      <div
        v-if="activeTab === 'text'"
        class="value-viewer-body"
        :class="{ 'no-wrap': !wrap, null: isNull }"
        tabindex="0"
      >
        <pre>{{ displayText }}</pre>
      </div>

      <div v-else-if="activeTab === 'json'" class="value-viewer-json">
        <JsonTree
          :value="info.json"
          :search="jsonSearch"
          :expand-depth="1"
          @copy="copyFromTree"
        />
      </div>

      <div v-else-if="activeTab === 'hex'" class="value-viewer-hex">
        <HexViewer :bytes="info.bytes" @copy="copyFromHex" />
      </div>

      <div v-else-if="activeTab === 'image'" class="value-viewer-image">
        <img
          v-if="!imageError"
          :src="imageSrc"
          :alt="column"
          @error="imageError = '图片无法加载，可能不是有效的图片数据。'"
        />
        <div v-else class="value-viewer-image-error">
          {{ imageError }}
        </div>
      </div>

      <div v-else-if="activeTab === 'html'" class="value-viewer-html">
        <iframe
          :srcdoc="htmlDoc"
          sandbox=""
          referrerpolicy="no-referrer"
          title="HTML 预览"
        ></iframe>
      </div>

      <footer class="value-viewer-foot">
        <span v-if="message">{{ message }}</span>
        <span v-else>只读预览，不会修改单元格或数据库。</span>
        <span class="value-viewer-esc">Esc 关闭</span>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.value-viewer-backdrop {
  z-index: 60;
}

.value-viewer {
  width: min(980px, calc(100vw - 56px));
  max-height: calc(100vh - 64px);
  display: flex;
  flex-direction: column;
  padding-bottom: 0;
}

.value-viewer-head {
  align-items: flex-start;
}

.value-viewer-title {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 8px;
  min-width: 0;
}

.value-viewer-title h2 {
  margin: 0;
  font-size: 15px;
  font-family: var(--font-mono);
}

.value-viewer-row,
.value-viewer-type {
  padding: 1px 6px;
  border-radius: 5px;
  background: var(--panel-3);
  color: var(--muted);
  font-size: 10px;
}

.value-viewer-meta {
  color: var(--faint);
  font-size: 10px;
}

.value-viewer-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  padding: 0 20px 10px;
}

.value-viewer-tabs .segment {
  min-height: 25px;
  padding: 0 9px;
  border: 1px solid transparent;
  border-radius: 5px;
  background: transparent;
  color: var(--muted);
  font-size: 11px;
}

.value-viewer-tabs .segment:hover:not(:disabled) {
  background: var(--hover);
  color: var(--text);
}

.value-viewer-tabs .segment.active {
  border-color: var(--border-strong);
  background: var(--accent-soft);
  color: var(--accent);
}

.value-viewer-toggle,
.value-viewer-encoding,
.value-viewer-search {
  display: flex;
  align-items: center;
  gap: 5px;
  color: var(--text-secondary);
  font-size: 11px;
}

.value-viewer-encoding select {
  min-height: 25px;
  width: auto;
  padding: 0 6px;
}

.value-viewer-search {
  min-width: 150px;
  padding: 0 7px;
  border: 1px solid var(--border-subtle);
  border-radius: 5px;
  background: var(--surface-well);
}

.value-viewer-search input {
  min-height: 24px;
  padding: 0;
  border: none;
  background: transparent;
}

.value-viewer-actions {
  margin-left: auto;
  display: flex;
  gap: 6px;
}

.value-viewer-notice {
  margin: 0 20px 8px;
  padding: 6px 9px;
  border-radius: 6px;
  background: var(--accent-soft);
  color: var(--text-secondary);
  font-size: 11px;
}

.value-viewer-body {
  margin: 0 20px;
  min-height: 160px;
  max-height: calc(100vh - 310px);
  overflow: auto;
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: var(--surface-well);
}

.value-viewer-body pre {
  margin: 0;
  padding: 12px 14px;
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 12px;
  line-height: 1.55;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  tab-size: 2;
}

.value-viewer-body.no-wrap pre {
  white-space: pre;
  overflow-wrap: normal;
}

.value-viewer-body.null pre {
  color: var(--faint);
  font-style: italic;
}

.value-viewer-json,
.value-viewer-hex {
  margin: 0 20px;
  max-height: calc(100vh - 310px);
  min-height: 160px;
  overflow: auto;
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: var(--surface-well);
}

.value-viewer-json {
  padding: 8px;
}

.value-viewer-image {
  display: grid;
  min-height: 220px;
  max-height: calc(100vh - 310px);
  margin: 0 20px;
  place-items: center;
  overflow: auto;
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background:
    linear-gradient(45deg, #1a1d23 25%, transparent 25%),
    linear-gradient(-45deg, #1a1d23 25%, transparent 25%),
    linear-gradient(45deg, transparent 75%, #1a1d23 75%),
    linear-gradient(-45deg, transparent 75%, #1a1d23 75%);
  background-color: #22262d;
  background-size: 16px 16px;
  background-position:
    0 0,
    0 8px,
    8px -8px,
    -8px 0;
}

.value-viewer-image img {
  max-width: 100%;
  max-height: calc(100vh - 340px);
  object-fit: contain;
}

.value-viewer-image-error {
  color: var(--muted);
  font-size: 11px;
}

.value-viewer-html {
  min-height: 220px;
  max-height: calc(100vh - 310px);
  margin: 0 20px;
  overflow: hidden;
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: #fff;
}

.value-viewer-html iframe {
  width: 100%;
  height: 100%;
  min-height: 220px;
  border: none;
  background: #fff;
}

.value-viewer-foot {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 20px 14px;
  color: var(--faint);
  font-size: 10px;
}

.value-viewer-esc {
  margin-left: auto;
}
</style>
