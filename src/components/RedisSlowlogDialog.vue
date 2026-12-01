<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import { writeClipboard } from "../lib/clipboard";
import type { RedisSlowlogEntry } from "../lib/types";

const props = defineProps<{
  open: boolean;
  connectionId: string;
  connectionName?: string;
  database: string;
  cluster?: boolean;
}>();

const emit = defineEmits<{ close: [] }>();

type SortKey = "id" | "timestamp" | "durationMicros" | "command";

const DEFAULT_COUNT = 100;
const MAX_COUNT = 1000;

const count = ref(DEFAULT_COUNT);
const entries = ref<RedisSlowlogEntry[]>([]);
const loading = ref(false);
const error = ref("");
const sortKey = ref<SortKey>("id");
const sortAsc = ref(false);
const selected = ref<RedisSlowlogEntry | null>(null);
const notice = ref("");
let request = 0;
let noticeTimer = 0;

const showClientColumns = computed(() =>
  entries.value.some((entry) => entry.clientAddr || entry.clientName),
);

const sortedEntries = computed(() => {
  const direction = sortAsc.value ? 1 : -1;
  const list = [...entries.value];
  list.sort((left, right) => {
    switch (sortKey.value) {
      case "command":
        return left.command.localeCompare(right.command) * direction;
      case "timestamp":
        return (left.timestamp - right.timestamp) * direction;
      case "durationMicros":
        return (left.durationMicros - right.durationMicros) * direction;
      default:
        return (left.id - right.id) * direction;
    }
  });
  return list;
});

function normalizeCount(): number {
  const parsed = Math.floor(Number(count.value));
  if (!Number.isFinite(parsed)) return DEFAULT_COUNT;
  return Math.min(MAX_COUNT, Math.max(1, parsed));
}

function formatTimestamp(seconds: number): string {
  const date = new Date(seconds * 1000);
  if (Number.isNaN(date.getTime())) return String(seconds);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function formatMicros(micros: number): string {
  return `${micros.toLocaleString("en-US")} µs`;
}

function formatMillis(micros: number): string {
  return `${(micros / 1000).toFixed(2)} ms`;
}

function sortIndicator(key: SortKey): string {
  if (sortKey.value !== key) return "";
  return sortAsc.value ? "▲" : "▼";
}

function toggleSort(key: SortKey) {
  if (sortKey.value === key) {
    sortAsc.value = !sortAsc.value;
    return;
  }
  sortKey.value = key;
  sortAsc.value = key === "command";
}

function flashNotice(message: string) {
  notice.value = message;
  window.clearTimeout(noticeTimer);
  noticeTimer = window.setTimeout(() => {
    notice.value = "";
  }, 2000);
}

async function load() {
  if (!props.connectionId) return;
  const next = normalizeCount();
  count.value = next;
  const current = ++request;
  loading.value = true;
  error.value = "";
  try {
    const result = await api.redisSlowlogGet(props.connectionId, next);
    if (current !== request) return;
    entries.value = result;
    selected.value = null;
  } catch (reason) {
    if (current !== request) return;
    entries.value = [];
    error.value = String(reason);
  } finally {
    if (current === request) loading.value = false;
  }
}

async function copyCommand() {
  if (!selected.value) return;
  try {
    await writeClipboard(selected.value.command);
    flashNotice("已复制命令");
  } catch {
    flashNotice("复制失败");
  }
}

function close() {
  emit("close");
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open || event.key !== "Escape") return;
  event.preventDefault();
  event.stopPropagation();
  if (selected.value) {
    selected.value = null;
  } else {
    close();
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      count.value = DEFAULT_COUNT;
      entries.value = [];
      error.value = "";
      sortKey.value = "id";
      sortAsc.value = false;
      selected.value = null;
      notice.value = "";
      document.addEventListener("keydown", onKeydown, true);
      void load();
    } else {
      document.removeEventListener("keydown", onKeydown, true);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown, true);
  window.clearTimeout(noticeTimer);
  request += 1;
});
</script>

<template>
  <template v-if="open">
    <div class="modal-backdrop" @click.self="close">
      <div
        class="modal confirm-modal export-modal redis-slowlog-modal"
        role="dialog"
        aria-modal="true"
        aria-label="Redis 慢日志"
      >
        <h2>Redis 慢日志</h2>
        <p class="result-export-summary">
          {{ connectionName ?? "Redis" }} · {{ database }} ·
          慢日志为实例级，不随数据库切换
        </p>
        <p v-if="cluster" class="redis-slowlog-cluster">
          <Icon name="warning" :size="13" />
          集群模式：仅显示当前连接节点的慢日志；节点选择将在后续版本提供。
        </p>

        <div class="redis-slowlog-toolbar">
          <label class="redis-slowlog-count">
            <span>条数</span>
            <input
              v-model.number="count"
              type="number"
              min="1"
              :max="MAX_COUNT"
              step="10"
              @keydown.enter.prevent="load"
            />
          </label>
          <span class="hint">默认 {{ DEFAULT_COUNT }}，最多 {{ MAX_COUNT }} 条</span>
          <div class="spacer"></div>
          <button class="button ghost compact" :disabled="loading" @click="load">
            <Icon
              name="refresh"
              :size="13"
              :class="{ 'redis-slowlog-spinner': loading }"
            />
            {{ loading ? "加载中…" : "刷新" }}
          </button>
        </div>

        <p v-if="error" class="redis-error">{{ error }}</p>
        <div v-else-if="loading && !entries.length" class="redis-empty">
          正在加载慢日志…
        </div>
        <div v-else-if="!entries.length" class="redis-slowlog-empty">
          <p>当前节点没有慢日志记录。</p>
          <p class="hint">
            可能未超过 slowlog-log-slower-than 阈值，或慢日志被禁用。
          </p>
        </div>
        <div v-else class="redis-slowlog-table-wrap">
          <table>
            <thead>
              <tr>
                <th @click="toggleSort('id')">
                  ID <span class="redis-slowlog-sort">{{ sortIndicator("id") }}</span>
                </th>
                <th @click="toggleSort('timestamp')">
                  时间
                  <span class="redis-slowlog-sort">{{ sortIndicator("timestamp") }}</span>
                </th>
                <th @click="toggleSort('durationMicros')">
                  耗时
                  <span class="redis-slowlog-sort">{{
                    sortIndicator("durationMicros")
                  }}</span>
                </th>
                <th @click="toggleSort('command')">
                  命令
                  <span class="redis-slowlog-sort">{{ sortIndicator("command") }}</span>
                </th>
                <th v-if="showClientColumns">客户端地址</th>
                <th v-if="showClientColumns">客户端名称</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="entry in sortedEntries"
                :key="entry.id"
                tabindex="0"
                @click="selected = entry"
                @keydown.enter.prevent="selected = entry"
              >
                <td class="redis-slowlog-num">{{ entry.id }}</td>
                <td class="redis-slowlog-time">
                  {{ formatTimestamp(entry.timestamp) }}
                </td>
                <td class="redis-slowlog-duration">
                  {{ formatMicros(entry.durationMicros) }}
                  <span class="hint">({{ formatMillis(entry.durationMicros) }})</span>
                </td>
                <td class="redis-slowlog-command" :title="entry.command">
                  {{ entry.command || "—" }}
                </td>
                <td v-if="showClientColumns" class="redis-slowlog-client">
                  {{ entry.clientAddr || "—" }}
                </td>
                <td v-if="showClientColumns" class="redis-slowlog-client">
                  {{ entry.clientName || "—" }}
                </td>
              </tr>
            </tbody>
          </table>
        </div>

        <p v-if="notice" class="redis-slowlog-notice" role="status">
          <Icon name="check" :size="13" />
          {{ notice }}
        </p>

        <div class="confirm-actions">
          <button class="button primary" @click="close">关闭</button>
        </div>
      </div>
    </div>

    <div
      v-if="selected"
      class="modal-backdrop"
      @click.self="selected = null"
    >
      <div
        class="modal confirm-modal redis-slowlog-detail"
        role="dialog"
        aria-modal="true"
        aria-label="慢日志详情"
      >
        <h2>慢日志 #{{ selected.id }}</h2>
        <dl class="redis-slowlog-detail-grid">
          <dt>时间</dt>
          <dd>
            {{ formatTimestamp(selected.timestamp) }}
            <span class="hint">（{{ selected.timestamp }} 秒）</span>
          </dd>
          <dt>耗时</dt>
          <dd>
            {{ formatMicros(selected.durationMicros) }}
            <span class="hint">（{{ formatMillis(selected.durationMicros) }}）</span>
          </dd>
          <dt>客户端地址</dt>
          <dd>{{ selected.clientAddr || "—" }}</dd>
          <dt>客户端名称</dt>
          <dd>{{ selected.clientName || "—" }}</dd>
        </dl>
        <div class="redis-slowlog-detail-command">
          <span class="redis-slowlog-detail-label">完整命令</span>
          <pre>{{ selected.command || "（空命令）" }}</pre>
        </div>
        <p v-if="notice" class="redis-slowlog-notice" role="status">
          <Icon name="check" :size="13" />
          {{ notice }}
        </p>
        <div class="confirm-actions">
          <button class="button ghost" @click="copyCommand">复制命令</button>
          <button class="button primary" @click="selected = null">关闭</button>
        </div>
      </div>
    </div>
  </template>
</template>

<style scoped>
.redis-slowlog-modal {
  width: min(980px, calc(100vw - 48px));
}

.redis-slowlog-cluster {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 10px 0 0;
  padding: 8px 10px;
  border: 1px solid var(--warning-border, var(--border));
  border-radius: 6px;
  background: var(--warning-soft, var(--panel-2));
  color: var(--warning);
  font-size: 11px;
  line-height: 1.5;
}

.redis-slowlog-toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 14px;
}

.redis-slowlog-count {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  font-size: 12px;
}

.redis-slowlog-count input {
  width: 82px;
}

.redis-slowlog-table-wrap {
  max-height: 50vh;
  margin-top: 12px;
  overflow: auto;
  border: 1px solid var(--border);
  border-radius: 6px;
}

.redis-slowlog-table-wrap table {
  width: 100%;
  border-collapse: separate;
  border-spacing: 0;
  font-size: 12px;
}

.redis-slowlog-table-wrap th {
  position: sticky;
  top: 0;
  z-index: 1;
  padding: 7px 10px;
  border-bottom: 1px solid var(--border);
  background: var(--panel-2);
  color: var(--muted);
  font-size: 11px;
  font-weight: 600;
  text-align: left;
  white-space: nowrap;
  cursor: pointer;
  user-select: none;
}

.redis-slowlog-table-wrap th:hover {
  color: var(--text);
}

.redis-slowlog-sort {
  color: var(--accent);
  font-size: 9px;
}

.redis-slowlog-table-wrap td {
  padding: 6px 10px;
  border-bottom: 1px solid var(--border-subtle);
  color: var(--text);
  vertical-align: top;
}

.redis-slowlog-table-wrap tbody tr:last-child td {
  border-bottom: 0;
}

.redis-slowlog-table-wrap tbody tr {
  cursor: pointer;
}

.redis-slowlog-table-wrap tbody tr:hover,
.redis-slowlog-table-wrap tbody tr:focus-visible {
  outline: none;
  background: var(--panel-2);
}

.redis-slowlog-num,
.redis-slowlog-time,
.redis-slowlog-duration {
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.redis-slowlog-command {
  max-width: 420px;
  overflow: hidden;
  font-family: var(--font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.redis-slowlog-client {
  max-width: 190px;
  overflow: hidden;
  font-family: var(--font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.redis-slowlog-empty {
  margin-top: 14px;
  padding: 22px 12px;
  border: 1px dashed var(--border);
  border-radius: 6px;
  text-align: center;
}

.redis-slowlog-empty p {
  margin: 0;
  color: var(--muted);
  font-size: 12px;
}

.redis-slowlog-empty p + p {
  margin-top: 6px;
}

.redis-slowlog-notice {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 10px 0 0;
  color: var(--accent);
  font-size: 12px;
}

.redis-slowlog-spinner {
  animation: redis-slowlog-spin 1s linear infinite;
}

@keyframes redis-slowlog-spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}

.redis-slowlog-detail {
  width: min(640px, calc(100vw - 48px));
}

.redis-slowlog-detail-grid {
  display: grid;
  grid-template-columns: 82px minmax(0, 1fr);
  gap: 8px 12px;
  margin: 12px 0 0;
  font-size: 12px;
}

.redis-slowlog-detail-grid dt {
  color: var(--muted);
}

.redis-slowlog-detail-grid dd {
  margin: 0;
  overflow-wrap: anywhere;
}

.redis-slowlog-detail-command {
  margin-top: 14px;
}

.redis-slowlog-detail-label {
  color: var(--muted);
  font-size: 12px;
  font-weight: 600;
}

.redis-slowlog-detail-command pre {
  max-height: 220px;
  margin: 6px 0 0;
  padding: 10px;
  overflow: auto;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--panel-2);
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 12px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
</style>
