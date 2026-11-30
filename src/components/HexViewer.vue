<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { formatByteSize } from "../lib/cell-detail";

const props = defineProps<{
  bytes: Uint8Array | null;
}>();

const emit = defineEmits<{
  copy: [text: string];
}>();

const BYTES_PER_LINE = 16;
const LINES_PER_PAGE = 256;
const page = ref(0);

const totalPages = computed(() => {
  if (!props.bytes?.length) return 1;
  return Math.ceil(props.bytes.length / (BYTES_PER_LINE * LINES_PER_PAGE));
});

watch(
  () => props.bytes,
  () => {
    page.value = 0;
  },
);

const pageBytes = computed(() => {
  const bytes = props.bytes;
  if (!bytes?.length) return new Uint8Array();
  const start = page.value * BYTES_PER_LINE * LINES_PER_PAGE;
  return bytes.subarray(start, start + BYTES_PER_LINE * LINES_PER_PAGE);
});

const lines = computed(() => {
  const bytes = pageBytes.value;
  const baseOffset = page.value * BYTES_PER_LINE * LINES_PER_PAGE;
  const result: Array<{
    offset: string;
    hex: string;
    ascii: string;
  }> = [];
  for (let index = 0; index < bytes.length; index += BYTES_PER_LINE) {
    const slice = bytes.subarray(index, index + BYTES_PER_LINE);
    const hex = Array.from(slice)
      .map((byte) => byte.toString(16).toUpperCase().padStart(2, "0"))
      .join(" ")
      .padEnd(BYTES_PER_LINE * 3 - 1, " ");
    let ascii = "";
    for (const byte of slice) {
      ascii += byte >= 32 && byte <= 126 ? String.fromCharCode(byte) : ".";
    }
    result.push({
      offset: (baseOffset + index)
        .toString(16)
        .toUpperCase()
        .padStart(8, "0"),
      hex,
      ascii,
    });
  }
  return result;
});

const dumpText = computed(() =>
  lines.value
    .map((line) => `${line.offset}  ${line.hex}  |${line.ascii}|`)
    .join("\n"),
);

function copyDump() {
  if (dumpText.value) emit("copy", dumpText.value);
}
</script>

<template>
  <div class="hex-viewer">
    <div v-if="!bytes || !bytes.length" class="hex-empty">
      没有可显示的字节。查询结果的 BLOB 占位不包含原始内容，请从表数据打开二进制列。
    </div>
    <template v-else>
      <div class="hex-toolbar">
        <span class="hint">
          {{ formatByteSize(bytes.length) }} · 16 字节 / 行
        </span>
        <span class="spacer"></span>
        <button class="button ghost compact" @click="copyDump">
          <Icon name="copy" :size="12" />
          复制当前页
        </button>
        <template v-if="totalPages > 1">
          <button
            class="button ghost compact"
            :disabled="page <= 0"
            @click="page -= 1"
          >
            上一页
          </button>
          <span class="hint">{{ page + 1 }} / {{ totalPages }}</span>
          <button
            class="button ghost compact"
            :disabled="page >= totalPages - 1"
            @click="page += 1"
          >
            下一页
          </button>
        </template>
      </div>
      <div class="hex-lines">
        <div v-for="line in lines" :key="line.offset" class="hex-line">
          <span class="hex-offset">{{ line.offset }}</span>
          <span class="hex-bytes">{{ line.hex }}</span>
          <span class="hex-ascii">|{{ line.ascii }}|</span>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.hex-viewer {
  display: flex;
  min-height: 200px;
  flex-direction: column;
  gap: 6px;
}

.hex-empty {
  padding: 20px;
  color: var(--faint);
  font-size: 11px;
  line-height: 1.6;
}

.hex-toolbar {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 4px 8px;
  border-bottom: 1px solid var(--border-subtle);
}

.hex-lines {
  min-height: 0;
  overflow: auto;
  padding: 6px 8px;
  font-family: var(--font-mono);
  font-size: 11px;
  line-height: 1.65;
}

.hex-line {
  display: grid;
  grid-template-columns: 72px minmax(300px, 1fr) minmax(140px, 0.8fr);
  gap: 10px;
  white-space: pre;
}

.hex-offset {
  color: var(--faint);
}

.hex-bytes {
  color: var(--text-secondary);
}

.hex-ascii {
  color: var(--muted);
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
