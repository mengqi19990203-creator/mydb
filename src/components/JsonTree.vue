<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";

defineOptions({ name: "JsonTree" });

const props = withDefaults(
  defineProps<{
    name?: string;
    value: unknown;
    path?: string;
    depth?: number;
    search?: string;
    expandDepth?: number;
  }>(),
  {
    name: "",
    path: "$",
    depth: 0,
    search: "",
    expandDepth: 1,
  },
);

const emit = defineEmits<{
  copy: [text: string];
}>();

const MAX_CHILDREN = 300;
const MAX_SEARCH_NODES = 2000;

const open = ref(props.depth < props.expandDepth);

const isObject = computed(
  () => typeof props.value === "object" && props.value !== null,
);
const isArray = computed(() => Array.isArray(props.value));
const isBranch = computed(() => isObject.value);
const typeLabel = computed(() => {
  if (props.value === null) return "null";
  if (Array.isArray(props.value)) return "array";
  if (typeof props.value === "object") return "object";
  if (typeof props.value === "string") return "string";
  return typeof props.value;
});

const searchTerm = computed(() => props.search.trim().toLowerCase());

const allKeys = computed<string[]>(() => {
  if (!isObject.value) return [];
  if (isArray.value) {
    return Array.from(
      { length: (props.value as unknown[]).length },
      (_, index) => String(index),
    );
  }
  return Object.keys(props.value as Record<string, unknown>);
});

const nodeLimitHit = computed(() => allKeys.value.length > MAX_CHILDREN);

const entries = computed<Array<{ key: string; value: unknown; path: string }>>(
  () =>
    allKeys.value.slice(0, MAX_CHILDREN).map((key) => ({
      key,
      value: (props.value as Record<string, unknown>)[key],
      path: childPath(props.path, key, isArray.value),
    })),
);

const branchSummary = computed(() => {
  if (isArray.value) {
    const length = (props.value as unknown[]).length;
    return `[${length} 项]`;
  }
  if (isObject.value) {
    const count = Object.keys(props.value as Record<string, unknown>).length;
    return `{${count} 个键}`;
  }
  return "";
});

const scalarText = computed(() => {
  if (props.value === null) return "null";
  if (typeof props.value === "string") return props.value;
  if (typeof props.value === "undefined") return "undefined";
  return String(props.value);
});

const ownMatches = computed(() => {
  if (!searchTerm.value) return false;
  if (props.name.toLowerCase().includes(searchTerm.value)) return true;
  return (
    !isBranch.value &&
    scalarText.value.toLowerCase().includes(searchTerm.value)
  );
});

/// Bounded recursive search so a huge document cannot freeze the dialog.
function containsSearch(value: unknown, term: string): boolean {
  let visited = 0;
  const visit = (candidate: unknown, key: string): boolean => {
    if (visited > MAX_SEARCH_NODES) return false;
    visited += 1;
    if (key.toLowerCase().includes(term)) return true;
    if (candidate === null || candidate === undefined) {
      return "null".includes(term) || String(candidate).includes(term);
    }
    if (typeof candidate !== "object") {
      return String(candidate).toLowerCase().includes(term);
    }
    if (Array.isArray(candidate)) {
      return candidate.some((entry, index) =>
        visit(entry, String(index)),
      );
    }
    return Object.entries(candidate as Record<string, unknown>).some(
      ([childKey, child]) => visit(child, childKey),
    );
  };
  return visit(value, props.name);
}

const subtreeMatches = computed(
  () => searchTerm.value !== "" && containsSearch(props.value, searchTerm.value),
);

watch(
  subtreeMatches,
  (matches) => {
    if (matches) open.value = true;
  },
  { immediate: true },
);

function childPath(base: string, key: string, array: boolean): string {
  if (array) return `${base}[${key}]`;
  if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(key)) return `${base}.${key}`;
  return `${base}[${JSON.stringify(key)}]`;
}

function toggle() {
  if (isBranch.value) open.value = !open.value;
}

function copyPath() {
  emit("copy", props.path);
}

function copyValue() {
  if (isBranch.value) {
    try {
      emit("copy", JSON.stringify(props.value, null, 2));
    } catch {
      emit("copy", String(props.value));
    }
    return;
  }
  if (typeof props.value === "string") {
    emit("copy", props.value);
  } else if (props.value === undefined) {
    emit("copy", "undefined");
  } else {
    emit("copy", String(props.value));
  }
}

function displayScalar(value: unknown): string {
  if (value === null) return "null";
  if (typeof value === "string") return value;
  if (typeof value === "undefined") return "undefined";
  return String(value);
}

function valueClass(value: unknown): string {
  if (value === null) return "null";
  if (typeof value === "string") return "string";
  if (typeof value === "number") return "number";
  if (typeof value === "boolean") return "boolean";
  return "other";
}
</script>

<template>
  <div class="json-tree-node" :style="{ marginLeft: depth === 0 ? '0' : '14px' }">
    <div
      class="json-tree-row"
      :class="{ match: ownMatches || subtreeMatches }"
    >
      <button
        v-if="isBranch"
        class="json-tree-toggle"
        :aria-label="open ? '折叠' : '展开'"
        @click="toggle"
      >
        <Icon :name="open ? 'chevron-down' : 'chevron-right'" :size="11" />
      </button>
      <span v-else class="json-tree-toggle-placeholder"></span>
      <span v-if="name" class="json-tree-key" :class="{ match: ownMatches }">
        {{ name }}
      </span>
      <span v-if="name" class="json-tree-colon">:</span>
      <template v-if="isBranch">
        <button class="json-tree-branch" @click="toggle">
          {{ open ? "" : branchSummary }}
        </button>
        <span class="json-tree-type">{{ typeLabel }}</span>
      </template>
      <span
        v-else
        class="json-tree-value"
        :class="[valueClass(value), { match: ownMatches }]"
      >
        {{ displayScalar(value) }}
      </span>
      <span class="json-tree-actions">
        <button class="json-tree-copy" title="复制值" @click="copyValue">
          <Icon name="copy" :size="11" />
        </button>
        <button class="json-tree-copy" title="复制路径" @click="copyPath">
          <Icon name="list" :size="11" />
        </button>
      </span>
    </div>
    <template v-if="isBranch && open">
      <JsonTree
        v-for="entry in entries"
        :key="entry.path"
        :name="entry.key"
        :value="entry.value"
        :path="entry.path"
        :depth="depth + 1"
        :search="search"
        :expand-depth="expandDepth"
        @copy="emit('copy', $event)"
      />
      <div v-if="nodeLimitHit" class="json-tree-limit">
        仅显示前 {{ MAX_CHILDREN }} 项，请复制原始 JSON 查看完整内容。
      </div>
    </template>
  </div>
</template>

<style scoped>
.json-tree-node {
  min-width: 0;
  font-family: var(--font-mono);
  font-size: 11px;
}

.json-tree-row {
  display: flex;
  align-items: flex-start;
  gap: 4px;
  min-height: 21px;
  padding: 1px 4px;
  border-radius: 4px;
  line-height: 1.55;
}

.json-tree-row:hover {
  background: var(--hover);
}

.json-tree-row.match {
  background: rgba(88, 166, 255, 0.1);
}

.json-tree-toggle,
.json-tree-copy {
  display: inline-grid;
  flex: none;
  place-items: center;
  width: 17px;
  height: 17px;
  padding: 0;
  border: none;
  border-radius: 3px;
  background: transparent;
  color: var(--faint);
}

.json-tree-toggle:hover,
.json-tree-copy:hover {
  background: var(--panel-3);
  color: var(--text);
}

.json-tree-toggle-placeholder {
  width: 17px;
  flex: none;
}

.json-tree-key {
  color: var(--accent);
  white-space: nowrap;
}

.json-tree-key.match {
  border-radius: 2px;
  background: rgba(88, 166, 255, 0.22);
}

.json-tree-colon {
  color: var(--faint);
}

.json-tree-branch {
  padding: 0;
  border: none;
  background: transparent;
  color: var(--faint);
  font-family: var(--font-mono);
  font-size: 10px;
}

.json-tree-type {
  color: var(--faint);
  font-size: 9px;
}

.json-tree-value {
  min-width: 0;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.json-tree-value.string {
  color: #a5d6a7;
}

.json-tree-value.number {
  color: #ffcc80;
}

.json-tree-value.boolean {
  color: #90caf9;
}

.json-tree-value.null {
  color: var(--faint);
  font-style: italic;
}

.json-tree-value.other {
  color: var(--text-secondary);
}

.json-tree-value.match {
  border-radius: 2px;
  background: rgba(88, 166, 255, 0.22);
}

.json-tree-actions {
  display: flex;
  margin-left: auto;
  gap: 1px;
  opacity: 0;
}

.json-tree-row:hover .json-tree-actions {
  opacity: 1;
}

.json-tree-limit {
  margin: 2px 0 2px 21px;
  color: var(--faint);
  font-family: var(--font-mono);
  font-size: 10px;
}
</style>
