<script setup lang="ts">
import { computed } from "vue";
import Icon from "./Icon.vue";
import type { Driver, HistoryEntry } from "../lib/types";

const props = defineProps<{
  entries: HistoryEntry[];
  loading: boolean;
  search: string;
  onlyCurrent: boolean;
  connectionId: string | null;
  driver: Driver | null;
}>();

const emit = defineEmits<{
  "update:search": [value: string];
  "update:only-current": [value: boolean];
  select: [entry: HistoryEntry];
  delete: [entry: HistoryEntry];
  clear: [];
  "clear-current": [];
}>();

const unsupported = computed(
  () => props.driver === "redis" || props.driver === "mongodb",
);

const currentCount = computed(() =>
  props.connectionId
    ? props.entries.filter(
        (entry) => entry.connectionId === props.connectionId,
      ).length
    : 0,
);

const filteredEntries = computed(() => {
  if (unsupported.value) return [];
  const query = props.search.trim().toLowerCase();
  return props.entries.filter((entry) => {
    if (props.onlyCurrent && entry.connectionId !== props.connectionId) {
      return false;
    }
    if (!query) return true;
    return [entry.sql, entry.connectionName, entry.error ?? ""]
      .join(" ")
      .toLowerCase()
      .includes(query);
  });
});

function formatTime(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const pad = (part: number) => String(part).padStart(2, "0");
  return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(
    date.getHours(),
  )}:${pad(date.getMinutes())}`;
}

function preview(sql: string): string {
  const compact = sql.replace(/\s+/g, " ").trim();
  return compact.length > 160 ? `${compact.slice(0, 160)}…` : compact;
}
</script>

<template>
  <div class="dock-history">
    <div v-if="!unsupported" class="dock-history-toolbar">
      <div class="sidebar-search history-search">
        <Icon name="search" :size="14" />
        <input
          :value="search"
          placeholder="搜索 SQL / 连接…"
          @input="emit('update:search', ($event.target as HTMLInputElement).value)"
          @keydown.esc.stop="emit('update:search', '')"
        />
        <button
          v-if="search"
          class="icon-button search-clear"
          title="清空搜索"
          aria-label="清空搜索"
          @click="emit('update:search', '')"
        >
          <Icon name="close" :size="12" />
        </button>
      </div>
      <div class="dock-history-scope">
        <label class="dock-history-scope-label">
          <input
            type="checkbox"
            :checked="onlyCurrent"
            @change="
              emit(
                'update:only-current',
                ($event.target as HTMLInputElement).checked,
              )
            "
          />
          只看当前连接
        </label>
        <button
          class="link-button history-clear-current"
          :disabled="!currentCount"
          :title="`清空当前连接的 ${currentCount} 条历史`"
          @click="emit('clear-current')"
        >
          清空当前连接
        </button>
      </div>
    </div>

    <div v-if="unsupported" class="panel-empty">
      Redis / MongoDB 命令不进入 SQL 历史；请在各自工作区的控制台查看会话内结果。
    </div>
    <div v-else class="history-panel-list">
      <div v-if="loading" class="panel-empty">
        <span class="spinner"></span>
        加载中…
      </div>
      <div v-else-if="!filteredEntries.length" class="panel-empty">
        {{ entries.length ? "没有匹配的历史" : "还没有执行记录" }}
      </div>

      <div
        v-for="entry in filteredEntries"
        :key="entry.id"
        class="history-panel-item"
        :class="{ failed: !entry.success }"
        role="button"
        tabindex="0"
        @click="emit('select', entry)"
        @keydown.enter.prevent="emit('select', entry)"
        @keydown.space.prevent="emit('select', entry)"
      >
        <div class="history-item-head">
          <span class="history-connection" :title="entry.connectionName">
            {{ entry.connectionName || "未知连接" }}
          </span>
          <span class="history-time">{{ formatTime(entry.executedAt) }}</span>
          <button
            class="icon-button history-delete"
            title="删除这条历史"
            aria-label="删除这条历史"
            @click.stop="emit('delete', entry)"
            @keydown.stop
          >
            <Icon name="trash" :size="12" />
          </button>
        </div>
        <code class="history-sql" :title="entry.sql">{{ preview(entry.sql) }}</code>
        <div class="history-panel-meta">
          <span class="history-status" :class="{ failed: !entry.success }">
            {{ entry.success ? "成功" : "失败" }}
          </span>
          <span v-if="entry.success">{{ entry.elapsedMs }} ms</span>
          <span v-else class="history-error-inline">{{ entry.error }}</span>
        </div>
      </div>
    </div>
  </div>
</template>
