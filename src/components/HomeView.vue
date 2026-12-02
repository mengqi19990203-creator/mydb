<script setup lang="ts">
import { computed } from "vue";
import DriverIcon from "./DriverIcon.vue";
import Icon from "./Icon.vue";
import type { ConnectionConfig, HistoryEntry, TableInfo } from "../lib/types";
import {
  HOME_RECENT_CONNECTIONS,
  HOME_RECENT_OBJECTS,
  HOME_RECENT_SQL,
  type HomeConnectionItem,
  type HomeObjectItem,
  type RecentObjectEntry,
} from "../lib/home-workspace";

type ConnectionStatus =
  | "idle"
  | "connecting"
  | "connected"
  | "failed"
  | "lost";

type QuickAction =
  | "create-table"
  | "er-diagram"
  | "schema-sync"
  | "data-sync"
  | "import-data";

const props = defineProps<{
  selected: ConnectionConfig | null;
  selectedId: string | null;
  connectionStatus: ConnectionStatus;
  connectionStatusLabel: string;
  connectionsCount: number;
  recentConnections: HomeConnectionItem[];
  favoriteConnections: HomeConnectionItem[];
  recentObjects: HomeObjectItem[];
  history: HistoryEntry[];
  historyLoading: boolean;
  commandKey: string;
  activeTable: TableInfo | null;
}>();

const emit = defineEmits<{
  "new-connection": [];
  "new-query": [];
  "select-connection": [id: string];
  "toggle-favorite": [id: string];
  "select-history": [entry: HistoryEntry];
  "open-object": [entry: RecentObjectEntry];
  "quick-action": [action: QuickAction];
}>();

const recentConnectionItems = computed(() =>
  props.recentConnections.slice(0, HOME_RECENT_CONNECTIONS),
);

const favoriteConnectionItems = computed(() => props.favoriteConnections);

const recentSqlEntries = computed(() =>
  props.history.slice(0, HOME_RECENT_SQL),
);

const recentObjectItems = computed(() =>
  props.recentObjects.slice(0, HOME_RECENT_OBJECTS),
);

const connectedCount = computed(() =>
  props.connectionStatus === "connected" ? 1 : 0,
);

const failedCount = computed(() =>
  props.connectionStatus === "failed" || props.connectionStatus === "lost"
    ? 1
    : 0,
);

const idleCount = computed(() =>
  Math.max(
    0,
    props.connectionsCount - connectedCount.value - failedCount.value,
  ),
);

const summary = computed(
  () =>
    `已连接 ${connectedCount.value} · 失败 ${failedCount.value} · 空闲 ${idleCount.value}`,
);

const canUseSql = computed(
  () =>
    Boolean(props.selected) &&
    props.selected?.driver !== "redis" &&
    props.selected?.driver !== "mongodb",
);

const readOnly = computed(() => Boolean(props.selected?.readOnly));

const createTableReason = computed(() => {
  if (!props.selected) return "请先选择连接";
  if (!canUseSql.value) return "当前连接不支持 SQL 表操作";
  if (readOnly.value) return "当前连接为只读";
  return "";
});

const sqlToolReason = computed(() => {
  if (!props.selected) return "请先选择连接";
  if (!canUseSql.value) return "当前连接不支持 SQL 工具";
  return "";
});

const importReason = computed(() => {
  if (!props.selected) return "请先选择连接";
  if (!canUseSql.value) return "当前连接不支持 SQL 表操作";
  if (readOnly.value) return "当前连接为只读";
  if (!props.activeTable || props.activeTable.kind !== "table") {
    return "请先打开一个表标签";
  }
  return "";
});

const quickActionHint = computed(() => {
  if (!props.selected) return "选择连接后可使用表与同步动作。";
  if (!canUseSql.value) return "Redis / MongoDB 连接请使用各自的工作区。";
  if (readOnly.value) return "只读连接下不能新建表或导入数据。";
  return "";
});

function itemStatus(item: HomeConnectionItem): {
  label: string;
  dot: ConnectionStatus | "unknown";
} {
  if (item.connection.id === props.selectedId) {
    return { label: props.connectionStatusLabel, dot: props.connectionStatus };
  }
  return { label: "未打开", dot: "unknown" };
}

function historyPreview(sql: string): string {
  const compact = sql.replace(/\s+/g, " ").trim();
  return compact.length > 150 ? `${compact.slice(0, 150)}…` : compact;
}

function formatHistoryTime(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const pad = (part: number) => String(part).padStart(2, "0");
  return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(
    date.getHours(),
  )}:${pad(date.getMinutes())}`;
}

function objectIcon(kind: string): "table" | "view" {
  return kind === "table" ? "table" : "view";
}

function objectKindLabel(kind: string): string {
  if (kind === "table") return "表";
  if (kind === "view") return "视图";
  if (kind === "matview") return "物化视图";
  return "对象";
}
</script>

<template>
  <section class="start-page home-page" aria-labelledby="home-title">
    <div class="start-canvas">
      <header class="start-head">
        <div class="start-kicker-row">
          <span class="start-kicker">主页</span>
          <span class="start-meta">{{ summary }}</span>
        </div>
        <h2 id="home-title">继续你的数据库工作</h2>
        <p class="start-desc">
          最近连接、收藏、最近 SQL 和对象都在这里。打开主页不会关闭或重置已有标签。
        </p>
        <div class="start-actions">
          <button
            class="start-command primary"
            @click="emit('new-connection')"
          >
            <span class="start-command-icon">
              <Icon name="plus" :size="15" />
            </span>
            <span>新建连接</span>
            <kbd class="start-kbd">{{ commandKey }}N</kbd>
          </button>
          <button class="start-command" @click="emit('new-query')">
            <span class="start-command-icon">
              <Icon name="code" :size="15" />
            </span>
            <span>新建查询</span>
            <kbd class="start-kbd">{{ commandKey }}T</kbd>
          </button>
        </div>
      </header>

      <div class="start-grid home-grid">
        <div class="home-main">
          <section
            class="home-section"
            aria-labelledby="home-recent-connections-title"
          >
            <header class="start-section-head">
              <h3
                id="home-recent-connections-title"
                class="start-section-title"
              >
                最近连接
              </h3>
              <span class="start-section-count">
                {{ recentConnectionItems.length }}
              </span>
            </header>
            <div
              v-if="!recentConnectionItems.length"
              class="start-empty"
            >
              还没有最近使用的连接。从左侧选择一个连接后会出现在这里。
            </div>
            <div v-else class="home-connection-grid">
              <div
                v-for="item in recentConnectionItems"
                :key="item.connection.id"
                class="home-connection-card"
                :class="{ active: item.connection.id === selectedId }"
                role="button"
                tabindex="0"
                :title="`打开 ${item.connection.name}`"
                @click="emit('select-connection', item.connection.id)"
                @keydown.enter="
                  emit('select-connection', item.connection.id)
                "
              >
                <span
                  class="home-conn-color"
                  :style="{ background: item.connection.color }"
                  aria-hidden="true"
                ></span>
                <DriverIcon
                  :driver="item.connection.driver"
                  :flavor="item.connection.flavor"
                  :size="18"
                />
                <span class="home-conn-body">
                  <span class="home-conn-name">
                    <span
                      class="home-conn-name-text"
                      :title="item.connection.name"
                    >
                      {{ item.connection.name }}
                    </span>
                    <span
                      v-if="item.connection.readOnly"
                      class="readonly-badge"
                    >
                      只读
                    </span>
                  </span>
                  <span class="home-conn-target" :title="item.target">
                    {{ item.target }}
                  </span>
                  <span class="home-conn-status">
                    <span
                      class="status-dot"
                      :class="itemStatus(item).dot"
                    ></span>
                    {{ itemStatus(item).label }}
                  </span>
                </span>
                <button
                  class="home-card-star"
                  :class="{ active: item.favorite }"
                  :title="item.favorite ? '取消收藏' : '收藏连接'"
                  :aria-label="
                    item.favorite ? '取消收藏' : '收藏连接'
                  "
                  @click.stop="
                    emit('toggle-favorite', item.connection.id)
                  "
                >
                  <Icon
                    :name="item.favorite ? 'star-filled' : 'star'"
                    :size="13"
                  />
                </button>
              </div>
            </div>
          </section>

          <section
            class="home-section"
            aria-labelledby="home-favorites-title"
          >
            <header class="start-section-head">
              <h3 id="home-favorites-title" class="start-section-title">
                收藏连接
              </h3>
              <span class="start-section-count">
                {{ favoriteConnectionItems.length }}
              </span>
            </header>
            <div
              v-if="!favoriteConnectionItems.length"
              class="start-empty"
            >
              在连接列表或最近连接中点击星标，常用连接会固定在这里。
            </div>
            <div v-else class="home-connection-grid">
              <div
                v-for="item in favoriteConnectionItems"
                :key="item.connection.id"
                class="home-connection-card"
                :class="{ active: item.connection.id === selectedId }"
                role="button"
                tabindex="0"
                :title="`打开 ${item.connection.name}`"
                @click="emit('select-connection', item.connection.id)"
                @keydown.enter="
                  emit('select-connection', item.connection.id)
                "
              >
                <span
                  class="home-conn-color"
                  :style="{ background: item.connection.color }"
                  aria-hidden="true"
                ></span>
                <DriverIcon
                  :driver="item.connection.driver"
                  :flavor="item.connection.flavor"
                  :size="18"
                />
                <span class="home-conn-body">
                  <span class="home-conn-name">
                    <span
                      class="home-conn-name-text"
                      :title="item.connection.name"
                    >
                      {{ item.connection.name }}
                    </span>
                    <span
                      v-if="item.connection.readOnly"
                      class="readonly-badge"
                    >
                      只读
                    </span>
                  </span>
                  <span class="home-conn-target" :title="item.target">
                    {{ item.target }}
                  </span>
                  <span class="home-conn-status">
                    <span
                      class="status-dot"
                      :class="itemStatus(item).dot"
                    ></span>
                    {{ itemStatus(item).label }}
                  </span>
                </span>
                <button
                  class="home-card-star active"
                  title="取消收藏"
                  aria-label="取消收藏"
                  @click.stop="
                    emit('toggle-favorite', item.connection.id)
                  "
                >
                  <Icon name="star-filled" :size="13" />
                </button>
              </div>
            </div>
          </section>

          <section
            class="home-section"
            aria-labelledby="home-recent-sql-title"
          >
            <header class="start-section-head">
              <h3 id="home-recent-sql-title" class="start-section-title">
                最近 SQL
              </h3>
              <span class="start-section-count">{{ history.length }}</span>
            </header>
            <div
              v-if="historyLoading && !history.length"
              class="start-empty"
            >
              正在读取最近 SQL…
            </div>
            <div v-else-if="!recentSqlEntries.length" class="start-empty">
              还没有执行记录。运行第一条查询后，最近 SQL 会出现在这里。
            </div>
            <div v-else class="start-recent-list">
              <button
                v-for="entry in recentSqlEntries"
                :key="entry.id"
                class="start-recent-row"
                :title="entry.sql"
                @click="emit('select-history', entry)"
              >
                <span
                  class="start-recent-mark"
                  :class="{ failed: !entry.success }"
                  aria-hidden="true"
                ></span>
                <span class="start-recent-body">
                  <code class="start-recent-sql">{{
                    historyPreview(entry.sql)
                  }}</code>
                  <span class="start-recent-meta">
                    <span class="start-recent-conn">
                      {{ entry.connectionName || "未知连接" }}
                    </span>
                    <span>{{ formatHistoryTime(entry.executedAt) }}</span>
                    <span v-if="entry.success"
                      >{{ entry.elapsedMs }} ms</span
                    >
                    <span v-else class="start-recent-failed">失败</span>
                  </span>
                </span>
                <Icon
                  class="start-recent-go"
                  name="chevron-right"
                  :size="13"
                />
              </button>
            </div>
            <div
              v-if="history.length > recentSqlEntries.length"
              class="start-footnote"
            >
              共 {{ history.length }} 条执行记录，这里显示最近
              {{ recentSqlEntries.length }} 条。
            </div>
          </section>
        </div>

        <aside class="start-rail">
          <section aria-labelledby="home-recent-objects-title">
            <header class="start-section-head">
              <h3
                id="home-recent-objects-title"
                class="start-section-title"
              >
                最近对象
              </h3>
              <span class="start-section-count">
                {{ recentObjectItems.length }}
              </span>
            </header>
            <div v-if="!recentObjectItems.length" class="start-empty">
              打开过的表或视图会出现在这里。
            </div>
            <div v-else class="start-object-list">
              <button
                v-for="item in recentObjectItems"
                :key="`${item.entry.connectionId}:${item.entry.database}:${item.entry.schema}:${item.entry.kind}:${item.entry.name}`"
                class="start-object-row"
                :title="`${item.connectionName} · ${item.entry.name} · ${item.scopeLabel || '当前库 / 模式'}`"
                @click="emit('open-object', item.entry)"
              >
                <Icon
                  :name="objectIcon(item.entry.kind)"
                  :size="13"
                />
                <span class="start-object-name">{{ item.entry.name }}</span>
                <span class="start-object-kind">
                  {{ objectKindLabel(item.entry.kind) }}
                </span>
              </button>
            </div>
            <div class="start-footnote">
              点击前会校验连接与对象是否仍然存在。
            </div>
          </section>

          <section
            class="home-section"
            aria-labelledby="home-quick-actions-title"
          >
            <header class="start-section-head">
              <h3
                id="home-quick-actions-title"
                class="start-section-title"
              >
                快捷动作
              </h3>
            </header>
            <div class="home-quick-actions">
              <button
                class="start-command home-quick-action"
                :disabled="Boolean(createTableReason)"
                :title="createTableReason || '新建表'"
                @click="emit('quick-action', 'create-table')"
              >
                <span class="start-command-icon">
                  <Icon name="table" :size="14" />
                </span>
                <span>新建表</span>
              </button>
              <button
                class="start-command home-quick-action"
                :disabled="Boolean(sqlToolReason)"
                :title="sqlToolReason || 'ER 图'"
                @click="emit('quick-action', 'er-diagram')"
              >
                <span class="start-command-icon">
                  <Icon name="diagram" :size="14" />
                </span>
                <span>ER 图</span>
              </button>
              <button
                class="start-command home-quick-action"
                :disabled="Boolean(sqlToolReason)"
                :title="sqlToolReason || '结构同步'"
                @click="emit('quick-action', 'schema-sync')"
              >
                <span class="start-command-icon">
                  <Icon name="structure" :size="14" />
                </span>
                <span>结构同步</span>
              </button>
              <button
                class="start-command home-quick-action"
                :disabled="Boolean(sqlToolReason)"
                :title="sqlToolReason || '数据同步'"
                @click="emit('quick-action', 'data-sync')"
              >
                <span class="start-command-icon">
                  <Icon name="sync" :size="14" />
                </span>
                <span>数据同步</span>
              </button>
              <button
                class="start-command home-quick-action"
                :disabled="Boolean(importReason)"
                :title="importReason || '导入数据'"
                @click="emit('quick-action', 'import-data')"
              >
                <span class="start-command-icon">
                  <Icon name="upload" :size="14" />
                </span>
                <span>导入数据</span>
              </button>
            </div>
            <div v-if="quickActionHint" class="start-footnote">
              {{ quickActionHint }}
            </div>
          </section>
        </aside>
      </div>
    </div>
  </section>
</template>
