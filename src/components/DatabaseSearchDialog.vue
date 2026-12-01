<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import type {
  DatabaseSearchError,
  DatabaseSearchRowHit,
  DatabaseSearchTableGroup,
  Driver,
  StructureSearchHit,
  StructureSearchMatch,
  TableInfo,
} from "../lib/types";

const props = defineProps<{
  open: boolean;
  connectionId: string;
  connectionName: string;
  driver: Driver;
  database: string | null;
  schema: string | null;
  tables: TableInfo[];
}>();

const emit = defineEmits<{
  close: [];
  "open-table": [payload: { table: string; filter: string; label: string }];
  "open-structure": [payload: { table: string; column: string }];
}>();

const BATCH_SIZE = 50;
const MAX_TABLES = 500;
const MAX_ROWS = 2000;

type Scope = "structure" | "data";
type StructureGroup = {
  schema: string | null;
  tableName: string;
  tableType: string;
  hits: StructureSearchHit[];
};

const scope = ref<Scope>("structure");
const term = ref("");
const tableFilter = ref("");
const selectedTables = ref<string[]>([]);
const perTableLimit = ref(20);
const structureHits = ref<StructureSearchHit[]>([]);
const groups = ref<DatabaseSearchTableGroup[]>([]);
const errors = ref<DatabaseSearchError[]>([]);
const fatalError = ref("");
const running = ref(false);
const stopRequested = ref(false);
const searched = ref(false);
const totalRows = ref(0);
const resultTruncated = ref(false);
const progress = ref({ done: 0, total: 0 });

let generation = 0;
let selectionTouched = false;

const searchableTables = computed(() =>
  props.tables.filter((table) =>
    ["table", "view", "matview"].includes(table.kind),
  ),
);

const filteredTables = computed(() => {
  const query = tableFilter.value.trim().toLowerCase();
  if (!query) return searchableTables.value;
  return searchableTables.value.filter((table) =>
    table.name.toLowerCase().includes(query),
  );
});

const trimmedTerm = computed(() => term.value.trim());

const canStructureSearch = computed(
  () => !running.value && Boolean(trimmedTerm.value),
);
const canDataSearch = computed(
  () =>
    !running.value &&
    Boolean(trimmedTerm.value) &&
    selectedTables.value.length > 0,
);

const scopeLabel = computed(() => {
  const parts = [props.connectionName];
  const namespace =
    props.driver === "postgres" ? props.schema : props.database;
  if (namespace) parts.push(namespace);
  return parts.join(" · ");
});

const structureGroups = computed<StructureGroup[]>(() => {
  const grouped = new Map<string, StructureGroup>();
  for (const hit of structureHits.value) {
    const key = `${hit.schema ?? ""}\u0000${hit.tableName}`;
    let group = grouped.get(key);
    if (!group) {
      group = {
        schema: hit.schema,
        tableName: hit.tableName,
        tableType: hit.tableType,
        hits: [],
      };
      grouped.set(key, group);
    }
    group.hits.push(hit);
  }
  return [...grouped.values()];
});

const allFailed = computed(
  () =>
    searched.value &&
    !running.value &&
    errors.value.length > 0 &&
    groups.value.length === 0 &&
    errors.value.length >= selectedTables.value.length,
);

function resetState() {
  generation += 1;
  scope.value = "structure";
  term.value = "";
  tableFilter.value = "";
  perTableLimit.value = 20;
  structureHits.value = [];
  groups.value = [];
  errors.value = [];
  fatalError.value = "";
  running.value = false;
  stopRequested.value = false;
  searched.value = false;
  totalRows.value = 0;
  resultTruncated.value = false;
  progress.value = { done: 0, total: 0 };
  selectionTouched = false;
  selectedTables.value = searchableTables.value.map((table) => table.name);
}

function clearResults() {
  generation += 1;
  structureHits.value = [];
  groups.value = [];
  errors.value = [];
  fatalError.value = "";
  searched.value = false;
  totalRows.value = 0;
  resultTruncated.value = false;
  progress.value = { done: 0, total: 0 };
}

function typeLabel(kind: string): string {
  const lower = kind.toLowerCase();
  if (lower === "view" || lower === "system view") return "视图";
  if (lower === "matview" || lower.includes("materialized")) return "物化视图";
  if (lower === "table" || lower === "base table") return "表";
  return kind;
}

function matchLabel(match: StructureSearchMatch): string {
  if (match === "name") return "名称";
  if (match === "comment") return "字段注释";
  if (match === "tableComment") return "表注释";
  return match;
}

function snippet(value: string | null | undefined): string {
  const text = (value ?? "").trim();
  return text.length > 90 ? `${text.slice(0, 90)}…` : text;
}

function groupKey(group: StructureGroup): string {
  return `${group.schema ?? ""}\u0000${group.tableName}`;
}

function hitKey(hit: StructureSearchHit): string {
  return `${hit.tableName}\u0000${hit.columnName ?? ""}\u0000${hit.matchedIn.join(",")}`;
}

function normalizeSelection() {
  const selected = new Set(selectedTables.value);
  selectedTables.value = searchableTables.value
    .map((table) => table.name)
    .filter((name) => selected.has(name));
}

function toggleTable(name: string) {
  selectionTouched = true;
  const index = selectedTables.value.indexOf(name);
  if (index >= 0) {
    selectedTables.value.splice(index, 1);
  } else {
    selectedTables.value.push(name);
  }
  normalizeSelection();
}

function selectAllTables() {
  selectionTouched = true;
  const selected = new Set(selectedTables.value);
  for (const table of filteredTables.value) selected.add(table.name);
  selectedTables.value = [...selected];
  normalizeSelection();
}

function invertTables() {
  selectionTouched = true;
  const selected = new Set(selectedTables.value);
  for (const table of filteredTables.value) {
    if (selected.has(table.name)) selected.delete(table.name);
    else selected.add(table.name);
  }
  selectedTables.value = [...selected];
  normalizeSelection();
}

function openTableByName(group: StructureGroup) {
  emit("open-table", {
    table: group.tableName,
    filter: "",
    label: `搜索：${trimmedTerm.value}`,
  });
}

function openStructureHit(hit: StructureSearchHit) {
  if (hit.columnName) {
    emit("open-structure", {
      table: hit.tableName,
      column: hit.columnName,
    });
    return;
  }
  emit("open-table", {
    table: hit.tableName,
    filter: "",
    label: `搜索：${trimmedTerm.value}`,
  });
}

function openDataRow(row: DatabaseSearchRowHit) {
  emit("open-table", {
    table: row.table,
    filter: row.filter,
    label: `搜索：${trimmedTerm.value}`,
  });
}

async function runStructureSearch() {
  const value = trimmedTerm.value;
  if (!value || running.value) return;
  clearResults();
  const token = generation;
  running.value = true;
  try {
    const hits = await api.searchDatabaseStructure(
      props.connectionId,
      props.database,
      props.schema,
      value,
      200,
    );
    if (generation !== token) return;
    structureHits.value = hits;
  } catch (reason) {
    if (generation === token) fatalError.value = String(reason);
  } finally {
    if (generation === token) {
      running.value = false;
      searched.value = true;
    }
  }
}

function stopSearch() {
  stopRequested.value = true;
}

async function runDataSearch() {
  const value = trimmedTerm.value;
  const selected = selectedTables.value.slice();
  if (!value || running.value) return;
  if (!selected.length) {
    fatalError.value = "请至少选择 1 张表";
    return;
  }
  if (selected.length > MAX_TABLES) {
    fatalError.value = `一次最多搜索 ${MAX_TABLES} 张表，请缩小范围`;
    return;
  }

  clearResults();
  const token = generation;
  running.value = true;
  stopRequested.value = false;
  progress.value = { done: 0, total: selected.length };
  perTableLimit.value = Math.min(
    100,
    Math.max(1, Math.floor(perTableLimit.value) || 20),
  );
  const limit = perTableLimit.value;

  try {
    for (let offset = 0; offset < selected.length; offset += BATCH_SIZE) {
      if (generation !== token || stopRequested.value) break;
      const remaining = MAX_ROWS - totalRows.value;
      if (remaining <= 0) {
        resultTruncated.value = true;
        break;
      }
      const batch = selected.slice(offset, offset + BATCH_SIZE);
      const result = await api.searchDatabaseData(
        props.connectionId,
        props.database,
        props.schema,
        batch,
        value,
        limit,
        remaining,
      );
      if (generation !== token) return;
      groups.value.push(...result.groups);
      errors.value.push(...result.errors);
      progress.value.done = Math.min(
        offset + result.scanned,
        selected.length,
      );
      totalRows.value += result.groups.reduce(
        (sum, group) => sum + group.rows.length,
        0,
      );
      if (result.truncated) {
        resultTruncated.value = true;
        break;
      }
      if (stopRequested.value) break;
    }
  } catch (reason) {
    if (generation === token) fatalError.value = String(reason);
  } finally {
    if (generation === token) {
      running.value = false;
      searched.value = true;
    }
  }
}

function formatValue(value: unknown): string {
  if (value === null || value === undefined) return "NULL";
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

function isNull(value: unknown): boolean {
  return value === null || value === undefined;
}

function highlightSegments(
  text: string,
): { text: string; hit: boolean }[] {
  const needle = trimmedTerm.value;
  if (!needle) return [{ text, hit: false }];
  const lower = text.toLowerCase();
  const lowerNeedle = needle.toLowerCase();
  const segments: { text: string; hit: boolean }[] = [];
  let start = 0;
  let index = lower.indexOf(lowerNeedle);
  while (index !== -1) {
    if (index > start) {
      segments.push({ text: text.slice(start, index), hit: false });
    }
    segments.push({
      text: text.slice(index, index + needle.length),
      hit: true,
    });
    start = index + needle.length;
    index = lower.indexOf(lowerNeedle, start);
  }
  if (start < text.length) {
    segments.push({ text: text.slice(start), hit: false });
  }
  return segments;
}

function runSearch() {
  if (scope.value === "structure") {
    void runStructureSearch();
  } else {
    void runDataSearch();
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) resetState();
  },
  { immediate: true },
);

watch(searchableTables, (tables) => {
  if (!props.open || selectionTouched) return;
  selectedTables.value = tables.map((table) => table.name);
});

watch(scope, () => {
  clearResults();
  if (
    scope.value === "data" &&
    !selectionTouched &&
    !selectedTables.value.length
  ) {
    selectedTables.value = searchableTables.value.map((table) => table.name);
  }
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal database-search-modal"
      role="dialog"
      aria-modal="true"
      aria-label="在数据库中搜索"
    >
      <header class="modal-header">
        <div>
          <h2>在数据库中搜索</h2>
          <p>{{ scopeLabel }} · 只读 SELECT，不会修改数据</p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>

      <div class="database-search-body">
        <div class="database-search-toolbar">
          <div class="segmented database-search-scope">
            <button
              class="segment"
              :class="{ active: scope === 'structure' }"
              :disabled="running"
              @click="scope = 'structure'"
            >
              结构
            </button>
            <button
              class="segment"
              :class="{ active: scope === 'data' }"
              :disabled="running"
              @click="scope = 'data'"
            >
              数据
            </button>
          </div>
          <div class="database-search-input">
            <Icon name="search" :size="15" />
            <input
              v-model="term"
              autofocus
              :placeholder="
                scope === 'structure'
                  ? '搜索表名、字段名、表注释、字段注释…'
                  : '搜索表行内容…'
              "
              @keydown.enter.prevent="runSearch"
            />
            <button
              class="button primary compact"
              :disabled="
                scope === 'structure'
                  ? !canStructureSearch
                  : !canDataSearch
              "
              @click="runSearch"
            >
              {{ scope === "structure" ? "搜索" : "开始搜索" }}
            </button>
          </div>
        </div>

        <p v-if="scope === 'structure'" class="database-search-hint">
          结构搜索覆盖表名、字段名、表注释和字段注释；点击字段打开表结构并定位，点击表打开表数据。
        </p>
        <p v-else class="database-search-hint warning">
          数据搜索会读取所选表的行数据（只读 SELECT），结果仅在本次会话中展示。
        </p>

        <div v-if="scope === 'data'" class="database-search-tables">
          <div class="database-search-tables-head">
            <span>
              搜索表（已选 {{ selectedTables.length }} /
              {{ searchableTables.length }}）
            </span>
            <button
              class="link-button"
              :disabled="running"
              @click="selectAllTables"
            >
              全选
            </button>
            <button
              class="link-button"
              :disabled="running"
              @click="invertTables"
            >
              反选
            </button>
          </div>
          <input
            v-model="tableFilter"
            class="database-search-table-filter"
            placeholder="筛选表名…"
            :disabled="running"
          />
          <div class="database-search-table-list">
            <label
              v-for="table in filteredTables"
              :key="table.name"
              class="database-search-table-item"
            >
              <input
                type="checkbox"
                :checked="selectedTables.includes(table.name)"
                :disabled="running"
                @change="toggleTable(table.name)"
              />
              <span>{{ table.name }}</span>
              <small>{{ typeLabel(table.kind) }}</small>
            </label>
            <div
              v-if="!filteredTables.length"
              class="database-search-hint"
            >
              没有匹配的表名。
            </div>
          </div>
        </div>

        <div v-if="scope === 'data'" class="database-search-options">
          <label>
            每表上限
            <input
              v-model.number="perTableLimit"
              type="number"
              min="1"
              max="100"
              :disabled="running"
            />
            行
          </label>
          <span class="hint">单次最多 {{ MAX_TABLES }} 张表 / {{ MAX_ROWS }} 行</span>
          <span class="spacer"></span>
          <span v-if="running" class="hint">
            已完成 {{ progress.done }} / {{ progress.total }} 张表
          </span>
          <button
            v-if="running"
            class="button ghost compact"
            :disabled="stopRequested"
            @click="stopSearch"
          >
            {{ stopRequested ? "停止中…" : "停止" }}
          </button>
        </div>

        <p v-if="fatalError" class="message error">{{ fatalError }}</p>

        <div v-if="scope === 'structure'" class="database-search-results">
          <div v-if="!searched && !running" class="panel-empty compact">
            输入关键字后按 Enter 或点击搜索。
          </div>
          <div v-else-if="running" class="panel-empty compact">
            正在搜索结构…
          </div>
          <div
            v-else-if="!structureHits.length"
            class="panel-empty compact"
          >
            没有匹配的表、字段或注释。
          </div>
          <div
            v-for="group in structureGroups"
            :key="groupKey(group)"
            class="database-search-group"
          >
            <button
              class="database-search-group-head"
              :title="`打开 ${group.tableName} 的数据`"
              @click="openTableByName(group)"
            >
              <Icon
                :name="group.tableType === 'VIEW' ? 'view' : 'table'"
                :size="13"
              />
              <strong>{{ group.tableName }}</strong>
              <span class="database-search-type">
                {{ typeLabel(group.tableType) }}
              </span>
              <span v-if="group.schema" class="database-search-scope">
                {{ group.schema }}
              </span>
              <span class="database-search-count">
                {{ group.hits.length }} 项
              </span>
            </button>
            <button
              v-for="hit in group.hits"
              :key="hitKey(hit)"
              class="database-search-hit"
              @click="openStructureHit(hit)"
            >
              <template v-if="hit.columnName">
                <Icon name="list" :size="12" />
                <span class="database-search-name">{{ hit.columnName }}</span>
                <span v-if="hit.columnComment" class="database-search-comment">
                  {{ snippet(hit.columnComment) }}
                </span>
              </template>
              <template v-else>
                <Icon name="table" :size="12" />
                <span class="database-search-name">
                  {{ hit.tableComment ? snippet(hit.tableComment) : "表名命中" }}
                </span>
              </template>
              <span
                v-for="match in hit.matchedIn"
                :key="match"
                class="database-search-badge"
              >
                {{ matchLabel(match) }}
              </span>
            </button>
          </div>
        </div>

        <div v-else class="database-search-results">
          <div v-if="!searched && !running" class="panel-empty compact">
            选择表后点击“开始搜索”。
          </div>
          <div v-else-if="running && !groups.length" class="panel-empty compact">
            正在读取表数据…
          </div>
          <div
            v-else-if="searched && !groups.length"
            class="panel-empty compact"
          >
            没有匹配的行。
          </div>
          <div
            v-for="group in groups"
            :key="group.table"
            class="database-search-group"
          >
            <div class="database-search-group-head static">
              <Icon name="table" :size="13" />
              <strong>{{ group.table }}</strong>
              <span class="database-search-type">
                {{ typeLabel(group.tableType) }}
              </span>
              <span class="database-search-count">
                命中 {{ group.rows.length }} 行
                <template v-if="group.truncated">（已达每表上限）</template>
              </span>
            </div>
            <div
              v-for="(row, index) in group.rows"
              :key="`${group.table}:${index}`"
              class="database-search-data-row"
            >
              <div class="database-search-cells">
                <div
                  v-for="(value, cellIndex) in row.row"
                  :key="cellIndex"
                  class="database-search-cell"
                  :class="{
                    matched: row.matchedColumns.includes(
                      row.columns[cellIndex] ?? '',
                    ),
                  }"
                >
                  <span class="database-search-cell-name">
                    {{ row.columns[cellIndex] }}
                  </span>
                  <span
                    class="database-search-cell-value"
                    :class="{ null: isNull(value) }"
                  >
                    <template
                      v-for="(segment, segmentIndex) in highlightSegments(
                        formatValue(value),
                      )"
                      :key="segmentIndex"
                    >
                      <mark v-if="segment.hit">{{ segment.text }}</mark>
                      <template v-else>{{ segment.text }}</template>
                    </template>
                  </span>
                </div>
              </div>
              <button
                class="button ghost compact database-search-open"
                @click="openDataRow(row)"
              >
                打开
              </button>
            </div>
          </div>
        </div>

        <div v-if="errors.length" class="database-search-errors">
          <div class="database-search-errors-head">
            部分表搜索失败（{{ errors.length }}）
          </div>
          <div
            v-for="error in errors"
            :key="error.table"
            class="database-search-error"
          >
            <strong>{{ error.table }}</strong>
            <span>{{ error.message }}</span>
          </div>
        </div>
        <p v-if="allFailed" class="message error">
          所有表都搜索失败，请检查连接状态与表权限。
        </p>
        <p v-if="resultTruncated" class="database-search-hint warning">
          结果过多，已停止继续收集（最多 {{ MAX_ROWS }} 行），请缩小表范围或关键词。
        </p>
      </div>

      <footer class="modal-footer">
        <span class="hint">关闭后清空本次关键词与结果</span>
        <div class="spacer"></div>
        <button class="button primary" @click="emit('close')">完成</button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.database-search-modal {
  width: min(1100px, calc(100vw - 48px));
  height: min(780px, calc(100vh - 64px));
  display: flex;
  flex-direction: column;
}

.database-search-body {
  min-height: 0;
  flex: 1;
  overflow: auto;
  padding: 12px 20px 16px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.database-search-toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
}

.database-search-scope {
  flex: none;
}

.database-search-scope .segment {
  padding: 4px 12px;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--muted);
  font-size: 11px;
  cursor: pointer;
}

.database-search-scope .segment.active {
  background: var(--accent-soft);
  color: var(--accent);
}

.database-search-input {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--surface-well);
}

.database-search-input input {
  flex: 1;
  min-width: 0;
  border: none;
  background: transparent;
  color: var(--text);
  outline: none;
  font-size: 13px;
}

.database-search-hint {
  margin: 0;
  color: var(--faint);
  font-size: 10px;
  line-height: 1.6;
}

.database-search-hint.warning {
  color: var(--warning, #d29922);
}

.database-search-tables {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 8px 10px;
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: var(--panel-2);
}

.database-search-tables-head {
  display: flex;
  align-items: center;
  gap: 10px;
  color: var(--muted);
  font-size: 11px;
}

.database-search-tables-head span {
  margin-right: auto;
}

.database-search-table-filter {
  height: 26px;
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--surface-well);
  color: var(--text);
  font-size: 11px;
}

.database-search-table-list {
  max-height: 170px;
  overflow: auto;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
  gap: 1px 12px;
}

.database-search-table-item {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  padding: 3px 4px;
  border-radius: 4px;
  color: var(--text-secondary);
  font-size: 11px;
  cursor: pointer;
}

.database-search-table-item:hover {
  background: var(--accent-soft);
}

.database-search-table-item span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
}

.database-search-table-item small {
  margin-left: auto;
  color: var(--faint);
  font-size: 9px;
}

.database-search-options {
  display: flex;
  align-items: center;
  gap: 12px;
  color: var(--muted);
  font-size: 11px;
}

.database-search-options label {
  display: flex;
  align-items: center;
  gap: 6px;
}

.database-search-options input[type="number"] {
  width: 64px;
  height: 26px;
  padding: 0 6px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--surface-well);
  color: var(--text);
}

.database-search-results {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.database-search-group {
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: var(--panel-2);
  overflow: hidden;
}

.database-search-group-head {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  padding: 8px 10px;
  border: 0;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--panel-3);
  color: var(--text);
  text-align: left;
  font-size: 12px;
}

button.database-search-group-head {
  cursor: pointer;
}

button.database-search-group-head:hover {
  background: var(--accent-soft);
}

.database-search-group-head strong {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
  font-size: 12px;
}

.database-search-type {
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--panel-2);
  color: var(--muted);
  font-size: 9px;
}

.database-search-scope {
  color: var(--faint);
  font-size: 10px;
}

.database-search-count {
  margin-left: auto;
  color: var(--muted);
  font-size: 10px;
}

.database-search-hit {
  display: flex;
  align-items: center;
  gap: 7px;
  width: 100%;
  padding: 6px 10px;
  border: 0;
  border-top: 1px solid var(--border-subtle);
  background: transparent;
  color: var(--text-secondary);
  text-align: left;
  font-size: 12px;
}

.database-search-hit:first-of-type {
  border-top: 0;
}

.database-search-hit:hover {
  background: var(--accent-soft);
  color: var(--text);
}

.database-search-name {
  flex: none;
  max-width: 40%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--font-mono);
}

.database-search-comment {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--muted);
  font-size: 11px;
}

.database-search-badge {
  flex: none;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--accent-soft);
  color: var(--accent);
  font-size: 9px;
}

.database-search-data-row {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 8px 10px;
  border-top: 1px solid var(--border-subtle);
}

.database-search-group .database-search-data-row:first-of-type {
  border-top: 0;
}

.database-search-cells {
  flex: 1;
  min-width: 0;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
  gap: 6px;
}

.database-search-cell {
  min-width: 0;
  padding: 4px 6px;
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  background: var(--surface-well);
}

.database-search-cell.matched {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.database-search-cell-name {
  display: block;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--faint);
  font-size: 9px;
  text-transform: uppercase;
}

.database-search-cell-value {
  display: -webkit-box;
  overflow: hidden;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  margin-top: 2px;
  color: var(--text-secondary);
  font-family: var(--font-mono);
  font-size: 11px;
  word-break: break-all;
  white-space: pre-wrap;
}

.database-search-cell-value.null {
  color: var(--faint);
  font-style: italic;
}

.database-search-cell-value mark {
  padding: 0 1px;
  border-radius: 2px;
  background: var(--warning, #d29922);
  color: #1c1c1e;
}

.database-search-open {
  flex: none;
  margin-top: 2px;
}

.database-search-errors {
  padding: 8px 10px;
  border: 1px solid color-mix(in srgb, var(--danger) 45%, transparent);
  border-radius: 8px;
  background: color-mix(in srgb, var(--danger) 8%, transparent);
}

.database-search-errors-head {
  margin-bottom: 4px;
  color: var(--danger);
  font-size: 11px;
  font-weight: 600;
}

.database-search-error {
  display: flex;
  gap: 8px;
  padding: 2px 0;
  color: var(--text-secondary);
  font-size: 10px;
}

.database-search-error strong {
  flex: none;
  color: var(--text);
  font-family: var(--font-mono);
  font-weight: 500;
}
</style>
