<script setup lang="ts">
import { nextTick, ref } from "vue";
import HistoryList from "./HistoryList.vue";
import Icon from "./Icon.vue";
import InfoPanel from "./InfoPanel.vue";
import ObjectInfoPanel from "./ObjectInfoPanel.vue";
import SessionsPanel from "./SessionsPanel.vue";
import {
  RIGHT_DOCK_TABS,
  type DockObject,
  type RightDockTab,
} from "../lib/right-dock";
import type { Driver, HistoryEntry } from "../lib/types";

const props = defineProps<{
  open: boolean;
  tab: RightDockTab;
  entries: HistoryEntry[];
  historyLoading: boolean;
  historySearch: string;
  historyOnlyCurrent: boolean;
  selectedConnectionId: string | null;
  connectionName: string;
  driver: Driver | null;
  readOnly: boolean;
  scope: string;
  object: DockObject | null;
  connectionStatus:
    | "idle"
    | "connecting"
    | "connected"
    | "failed"
    | "lost";
}>();

const emit = defineEmits<{
  close: [];
  "update:tab": [tab: RightDockTab];
  "update:history-search": [value: string];
  "update:history-only-current": [value: boolean];
  "select-history": [entry: HistoryEntry];
  "delete-history": [entry: HistoryEntry];
  "clear-history": [];
  "clear-history-current": [];
  status: [message: string];
  reconnect: [];
  "open-structure": [object: DockObject];
  locate: [object: DockObject];
  "open-server-activity": [];
}>();

const tablist = ref<HTMLElement | null>(null);

function onTablistKeydown(event: KeyboardEvent) {
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  event.preventDefault();
  const index = RIGHT_DOCK_TABS.findIndex((item) => item.id === props.tab);
  const direction = event.key === "ArrowRight" ? 1 : -1;
  const next =
    (index + direction + RIGHT_DOCK_TABS.length) % RIGHT_DOCK_TABS.length;
  emit("update:tab", RIGHT_DOCK_TABS[next].id);
  void nextTick(() => {
    tablist.value
      ?.querySelectorAll<HTMLElement>('[role="tab"]')
      .item(next)
      .focus();
  });
}

const canClearHistory = () =>
  props.tab === "history" &&
  props.driver !== "redis" &&
  props.driver !== "mongodb";
</script>

<template>
  <aside v-if="open" class="right-dock" aria-label="右侧工作台">
    <div class="right-dock-header">
      <div
        ref="tablist"
        class="right-dock-tabs"
        role="tablist"
        aria-label="右侧工作台页签"
        @keydown="onTablistKeydown"
      >
        <button
          v-for="item in RIGHT_DOCK_TABS"
          :key="item.id"
          class="right-dock-tab"
          :class="{ active: tab === item.id }"
          role="tab"
          :aria-selected="tab === item.id"
          :tabindex="tab === item.id ? 0 : -1"
          :title="item.label"
          @click="emit('update:tab', item.id)"
        >
          <Icon :name="item.icon" :size="13" />
          <span>{{ item.label }}</span>
        </button>
      </div>
      <div class="panel-actions">
        <button
          v-if="canClearHistory()"
          class="icon-button"
          title="清空历史"
          aria-label="清空历史"
          :disabled="!entries.length"
          @click="emit('clear-history')"
        >
          <Icon name="trash" :size="14" />
        </button>
        <button
          class="icon-button"
          title="关闭右侧工作台"
          aria-label="关闭右侧工作台"
          @click="emit('close')"
        >
          <Icon name="close" :size="14" />
        </button>
      </div>
    </div>

    <div class="right-dock-body">
      <HistoryList
        v-if="tab === 'history'"
        :entries="entries"
        :loading="historyLoading"
        :search="historySearch"
        :only-current="historyOnlyCurrent"
        :connection-id="selectedConnectionId"
        :driver="driver"
        @update:search="emit('update:history-search', $event)"
        @update:only-current="emit('update:history-only-current', $event)"
        @select="emit('select-history', $event)"
        @delete="emit('delete-history', $event)"
        @clear="emit('clear-history')"
        @clear-current="emit('clear-history-current')"
      />
      <InfoPanel
        v-else-if="tab === 'info'"
        active
        :connection-id="selectedConnectionId"
        :connection-name="connectionName"
        :driver="driver"
        :scope="scope"
        :read-only="readOnly"
        :connection-status="connectionStatus"
        @reconnect="emit('reconnect')"
        @status="emit('status', $event)"
      />
      <ObjectInfoPanel
        v-else-if="tab === 'object'"
        active
        :connection-id="selectedConnectionId"
        :driver="driver"
        :object="object"
        :read-only="readOnly"
        :connection-status="connectionStatus"
        @status="emit('status', $event)"
        @open-structure="emit('open-structure', $event)"
        @locate="emit('locate', $event)"
      />
      <SessionsPanel
        v-else
        active
        :connection-id="selectedConnectionId"
        :driver="driver"
        :read-only="readOnly"
        @status="emit('status', $event)"
        @open-server-activity="emit('open-server-activity')"
      />
    </div>
  </aside>
</template>
