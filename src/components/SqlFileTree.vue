<script setup lang="ts">
import Icon from "./Icon.vue";
import type { SqlFileEntry } from "../lib/types";

defineProps<{
  entries: SqlFileEntry[];
  childrenMap: Record<string, SqlFileEntry[]>;
  expanded: Record<string, boolean>;
  loading: Record<string, boolean>;
  activeFilePath: string | null;
}>();

const emit = defineEmits<{
  toggle: [path: string];
  open: [path: string];
  bookmark: [path: string];
}>();
</script>

<template>
  <div class="sql-file-tree">
    <template v-for="entry in entries" :key="entry.path">
      <div
        class="sql-file-row"
        :class="{
          'sql-file-row-active': !entry.isDir && entry.path === activeFilePath,
        }"
        :style="{ paddingLeft: `${10 + (entry.isDir ? 0 : 14)}px` }"
        role="button"
        tabindex="0"
        :title="entry.path"
        @click="entry.isDir ? emit('toggle', entry.path) : emit('open', entry.path)"
        @keydown.enter.prevent="
          entry.isDir ? emit('toggle', entry.path) : emit('open', entry.path)
        "
      >
        <Icon
          v-if="entry.isDir"
          :name="expanded[entry.path] ? 'chevron-down' : 'chevron-right'"
          :size="12"
        />
        <Icon v-else name="code" :size="12" />
        <span class="sql-file-name">{{ entry.name }}</span>
        <span v-if="loading[entry.path]" class="hint">…</span>
        <button
          v-if="!entry.isDir"
          class="icon-button sql-file-star"
          title="收藏此文件"
          @click.stop="emit('bookmark', entry.path)"
        >
          <Icon name="star" :size="12" />
        </button>
      </div>
      <div
        v-if="entry.isDir && expanded[entry.path]"
        class="sql-file-children"
      >
        <span v-if="loading[entry.path]" class="hint sql-file-tree-note">
          加载中…
        </span>
        <SqlFileTree
          v-else-if="childrenMap[entry.path]?.length"
          :entries="childrenMap[entry.path]"
          :children-map="childrenMap"
          :expanded="expanded"
          :loading="loading"
          :active-file-path="activeFilePath"
          @toggle="emit('toggle', $event)"
          @open="emit('open', $event)"
          @bookmark="emit('bookmark', $event)"
        />
        <span v-else class="hint sql-file-tree-note">空文件夹</span>
      </div>
    </template>
  </div>
</template>

<style scoped>
.sql-file-tree {
  display: flex;
  flex-direction: column;
}

.sql-file-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 26px;
  padding-right: 8px;
  border-radius: 5px;
  color: var(--text);
  font-size: 12px;
  cursor: pointer;
  user-select: none;
}

.sql-file-row:hover {
  background: var(--hover, rgba(255, 255, 255, 0.06));
}

.sql-file-row-active {
  background: var(--accent-soft);
  color: var(--accent-solid);
}

.sql-file-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sql-file-star {
  opacity: 0;
  width: 20px;
  height: 20px;
}

.sql-file-row:hover .sql-file-star {
  opacity: 1;
}

.sql-file-children {
  display: flex;
  flex-direction: column;
}

.sql-file-tree-note {
  padding: 2px 10px 2px 28px;
  font-size: 11px;
}
</style>
