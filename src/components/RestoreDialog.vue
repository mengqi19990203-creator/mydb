<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openPath } from "@tauri-apps/plugin-opener";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import type {
  ConnectionConfig,
  Driver,
  MongoDumpSummary,
  RestoreOptions,
  RestoreProgress,
  RestoreRecord,
  RestoreSourcePreview,
  RestoreSummary,
  SqliteBackupSummary,
} from "../lib/types";

const props = defineProps<{
  open: boolean;
  connections: ConnectionConfig[];
  defaultConnectionId: string | null;
  initialPath?: string | null;
  initialConnectionId?: string | null;
}>();

const emit = defineEmits<{
  close: [];
  restored: [];
}>();

const KIND_LABELS: Record<string, string> = {
  sql: "SQL 脚本",
  nb3: "Navicat .nb3 备份",
  sqlite: "SQLite 数据库文件",
  "mongo-dump": "MongoDB 备份目录",
};

const DRIVER_LABELS: Record<string, string> = {
  sqlite: "SQLite",
  mysql: "MySQL",
  postgres: "PostgreSQL",
  mongodb: "MongoDB",
  redis: "Redis",
};

const tab = ref<"restore" | "history">("restore");
const connectionId = ref("");
const sourcePath = ref("");
const preview = ref<RestoreSourcePreview | null>(null);
const previewing = ref(false);
const error = ref("");
const running = ref(false);
const cancelling = ref(false);
const operationId = ref("");
const progress = ref<RestoreProgress | null>(null);
const summary = ref<RestoreSummary | null>(null);
const options = ref<RestoreOptions>(defaultOptions());
const history = ref<RestoreRecord[]>([]);
const historyLoading = ref(false);
const sqliteBackupPath = ref("");
const sqliteBackupResult = ref<SqliteBackupSummary | null>(null);
const mongoDumpDir = ref("");
const mongoDumpResult = ref<MongoDumpSummary | null>(null);
let unlisten: UnlistenFn | undefined;

function defaultOptions(): RestoreOptions {
  return {
    stopOnError: true,
    useTransaction: false,
    dropExisting: false,
    restoreIndexes: true,
    batchSize: 1000,
  };
}

const supportedConnections = computed(() =>
  props.connections.filter(
    (connection) =>
      connection.driver !== "redis" && connection.driver !== undefined,
  ),
);

const selectedConnection = computed(
  () =>
    supportedConnections.value.find(
      (connection) => connection.id === connectionId.value,
    ) ?? null,
);

const selectedDriver = computed<Driver | "">(
  () => selectedConnection.value?.driver ?? "",
);

const isSqlite = computed(() => selectedDriver.value === "sqlite");
const isMongo = computed(() => selectedDriver.value === "mongodb");
const kind = computed(() => preview.value?.kind ?? "");
const canStart = computed(
  () => Boolean(connectionId.value) && Boolean(sourcePath.value.trim()) && !running.value,
);

const progressPercent = computed(() => {
  const current = progress.value;
  if (!current || !current.total) return null;
  return Math.min(100, Math.round((current.index / current.total) * 100));
});

const canResumeSummary = computed(
  () =>
    Boolean(summary.value?.record.canResume) &&
    summary.value?.record.sourceKind !== "sqlite",
);

function formatBytes(value: number): string {
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
  if (value < 1024 * 1024 * 1024) {
    return `${(value / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${(value / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function formatTime(value: string | null): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString("zh-CN", { hour12: false });
}

function baseName(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, "");
  const index = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  return index >= 0 ? trimmed.slice(index + 1) : trimmed;
}

function statusLabel(status: string): string {
  switch (status) {
    case "running":
      return "进行中";
    case "success":
      return "成功";
    case "failed":
      return "失败";
    case "cancelled":
      return "已取消";
    default:
      return status;
  }
}

function kindLabel(value: string | null | undefined): string {
  if (!value) return "未知";
  return KIND_LABELS[value] ?? value;
}

function driverLabel(value: string | null | undefined): string {
  if (!value) return "未知";
  return DRIVER_LABELS[value] ?? value;
}

function newOperationId(): string {
  return `restore-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

function connectionOf(id: string): ConnectionConfig | undefined {
  return props.connections.find((connection) => connection.id === id);
}

function initialize() {
  tab.value = "restore";
  error.value = "";
  running.value = false;
  cancelling.value = false;
  progress.value = null;
  summary.value = null;
  preview.value = null;
  previewing.value = false;
  sqliteBackupResult.value = null;
  mongoDumpResult.value = null;
  options.value = defaultOptions();
  const preferred =
    (props.initialConnectionId &&
      supportedConnections.value.find(
        (connection) => connection.id === props.initialConnectionId,
      )?.id) ||
    (props.defaultConnectionId &&
      supportedConnections.value.find(
        (connection) => connection.id === props.defaultConnectionId,
      )?.id) ||
    supportedConnections.value[0]?.id ||
    "";
  connectionId.value = preferred;
  sourcePath.value = props.initialPath?.trim() ?? "";
  if (sourcePath.value) {
    void loadPreview();
  }
  void loadHistory();
}

watch(
  () => props.open,
  (open) => {
    if (open) initialize();
  },
);

watch(connectionId, () => {
  preview.value = null;
  summary.value = null;
  error.value = "";
  sqliteBackupResult.value = null;
  mongoDumpResult.value = null;
  sqliteBackupPath.value = "";
  mongoDumpDir.value = "";
});

watch(sourcePath, (path) => {
  if (preview.value && preview.value.path !== path.trim()) {
    preview.value = null;
  }
});

async function pickSource(kindHint: "file" | "directory") {
  const driver = selectedDriver.value;
  if (!driver) {
    error.value = "请先选择目标连接";
    return;
  }
  if (kindHint === "directory" || driver === "mongodb") {
    const path = await openDialog({ directory: true, multiple: false });
    if (typeof path === "string") {
      sourcePath.value = path;
      await loadPreview();
    }
    return;
  }
  const filters =
    driver === "sqlite"
      ? [
          { name: "SQLite 数据库", extensions: ["db", "sqlite", "sqlite3"] },
          { name: "SQL 脚本", extensions: ["sql"] },
        ]
      : [
          { name: "SQL / Navicat 备份", extensions: ["sql", "nb3"] },
        ];
  const path = await openDialog({ multiple: false, filters });
  if (typeof path === "string") {
    sourcePath.value = path;
    await loadPreview();
  }
}

async function loadPreview() {
  const path = sourcePath.value.trim();
  const targetId = connectionId.value;
  if (!targetId || !path) {
    error.value = "请选择目标连接和恢复源";
    return;
  }
  previewing.value = true;
  error.value = "";
  try {
    const result = await api.previewRestoreSource(targetId, path);
    if (connectionId.value !== targetId || sourcePath.value.trim() !== path) {
      return;
    }
    preview.value = result;
    summary.value = null;
  } catch (message) {
    if (connectionId.value !== targetId || sourcePath.value.trim() !== path) {
      return;
    }
    preview.value = null;
    error.value = String(message);
  } finally {
    previewing.value = false;
  }
}

function clearSource() {
  sourcePath.value = "";
  preview.value = null;
  error.value = "";
}

async function startRestore(startIndex: number | null) {
  if (!canStart.value) return;
  error.value = "";
  if (!preview.value || preview.value.path !== sourcePath.value.trim()) {
    await loadPreview();
    if (!preview.value) return;
  }
  const id = newOperationId();
  operationId.value = id;
  running.value = true;
  cancelling.value = false;
  progress.value = null;
  summary.value = null;
  try {
    const result = await api.executeRestore(
      connectionId.value,
      sourcePath.value.trim(),
      startIndex,
      options.value,
      id,
    );
    summary.value = result;
    if (result.record.status === "success") {
      emit("restored");
    }
  } catch (message) {
    error.value = String(message);
  } finally {
    running.value = false;
    cancelling.value = false;
    operationId.value = "";
    void loadHistory();
  }
}

async function cancelRun() {
  if (!running.value || !operationId.value) return;
  cancelling.value = true;
  try {
    await api.cancelRestore(operationId.value);
  } catch (message) {
    error.value = String(message);
  }
}

async function resumeSummary() {
  const record = summary.value?.record;
  if (!record) return;
  await startRestore(record.nextIndex);
}

async function loadHistory() {
  historyLoading.value = true;
  try {
    history.value = await api.listRestoreHistory();
  } catch (message) {
    error.value = String(message);
  } finally {
    historyLoading.value = false;
  }
}

async function resumeRecord(record: RestoreRecord) {
  if (!connectionOf(record.connectionId)) {
    error.value = "记录对应的连接已删除，无法继续恢复";
    return;
  }
  tab.value = "restore";
  connectionId.value = record.connectionId;
  sourcePath.value = record.sourcePath;
  preview.value = null;
  summary.value = null;
  await startRestore(record.nextIndex);
}

async function removeRecord(record: RestoreRecord) {
  try {
    await api.deleteRestoreHistory(record.id);
    history.value = history.value.filter((item) => item.id !== record.id);
  } catch (message) {
    error.value = String(message);
  }
}

async function clearHistory() {
  try {
    await api.clearRestoreHistory();
    history.value = [];
  } catch (message) {
    error.value = String(message);
  }
}

async function pickSqliteBackupPath() {
  const connection = selectedConnection.value;
  if (!connection || connection.driver !== "sqlite") return;
  const stamp = new Date()
    .toISOString()
    .slice(0, 19)
    .replace(/[-:T]/g, "")
    .slice(0, 15);
  const path = await saveDialog({
    defaultPath: `${connection.name}-backup-${stamp}.db`,
    filters: [{ name: "SQLite 数据库", extensions: ["db", "sqlite", "sqlite3"] }],
  });
  if (typeof path === "string") {
    sqliteBackupPath.value = path;
  }
}

async function runSqliteBackup() {
  if (!connectionId.value || !sqliteBackupPath.value.trim()) return;
  error.value = "";
  try {
    sqliteBackupResult.value = await api.backupSqliteDatabase(
      connectionId.value,
      sqliteBackupPath.value.trim(),
    );
  } catch (message) {
    error.value = String(message);
  }
}

async function pickMongoDumpDir() {
  const path = await openDialog({ directory: true, multiple: false });
  if (typeof path === "string") {
    mongoDumpDir.value = path;
  }
}

async function runMongoDump() {
  if (!connectionId.value || !mongoDumpDir.value.trim()) return;
  error.value = "";
  mongoDumpResult.value = null;
  try {
    mongoDumpResult.value = await api.dumpMongoDatabase(
      connectionId.value,
      mongoDumpDir.value.trim(),
      newOperationId(),
    );
  } catch (message) {
    error.value = String(message);
  }
}

async function openTarget(path: string | null) {
  if (!path) return;
  try {
    await openPath(path);
  } catch (message) {
    error.value = String(message);
  }
}

onMounted(async () => {
  unlisten = await listen<RestoreProgress>("restore:progress", (event) => {
    if (event.payload.operationId === operationId.value) {
      progress.value = event.payload;
    }
  });
});

onBeforeUnmount(() => {
  unlisten?.();
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal restore-modal"
      role="dialog"
      aria-modal="true"
      aria-label="备份与恢复"
    >
      <header class="modal-header">
        <div>
          <h2>备份与恢复</h2>
          <p>从 SQL / Navicat .nb3 / SQLite 文件 / MongoDB 备份恢复数据</p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>

      <div class="restore-toolbar">
        <div class="segmented">
          <button
            class="segment"
            :class="{ active: tab === 'restore' }"
            @click="tab = 'restore'"
          >
            恢复
          </button>
          <button
            class="segment"
            :class="{ active: tab === 'history' }"
            @click="tab = 'history'"
          >
            历史 {{ history.length }}
          </button>
        </div>
        <span class="spacer"></span>
        <button
          v-if="tab === 'history'"
          class="button ghost compact"
          :disabled="historyLoading || running"
          @click="loadHistory"
        >
          <Icon name="refresh" :size="14" />
          刷新
        </button>
      </div>

      <div class="restore-body">
        <p v-if="error" class="data-message error">{{ error }}</p>

        <template v-if="tab === 'restore'">
          <p class="restore-banner">
            恢复会直接写入目标连接；SQLite 恢复会替换整个数据库文件，并自动保留一份安全副本。执行前请确认目标连接与备份来源。
          </p>

          <div class="restore-grid">
            <label class="restore-field">
              <span>目标连接</span>
              <select v-model="connectionId" :disabled="running">
                <option
                  v-for="connection in supportedConnections"
                  :key="connection.id"
                  :value="connection.id"
                >
                  {{ connection.name }} · {{ driverLabel(connection.driver) }}
                </option>
              </select>
              <small v-if="selectedConnection" class="restore-hint">
                {{ driverLabel(selectedConnection.driver) }}
                <template v-if="selectedConnection.database">
                  · {{ selectedConnection.database }}
                </template>
                <template v-if="selectedConnection.file">
                  · {{ baseName(selectedConnection.file) }}
                </template>
                <template v-if="selectedConnection.readOnly"> · 只读</template>
              </small>
            </label>

            <div class="restore-field">
              <span>恢复源</span>
              <div class="restore-path-row">
                <input
                  v-model="sourcePath"
                  :disabled="running || previewing"
                  :placeholder="
                    isMongo
                      ? '选择 mydb MongoDB 备份目录'
                      : isSqlite
                        ? '选择 .db / .sqlite / .sql 文件'
                        : '选择 .sql / .nb3 文件'
                  "
                  @keydown.enter.prevent="loadPreview"
                />
                <button
                  class="button ghost compact"
                  :disabled="running || previewing || !selectedDriver"
                  @click="pickSource(isMongo ? 'directory' : 'file')"
                >
                  选择
                </button>
                <button
                  v-if="sourcePath"
                  class="button ghost compact"
                  :disabled="running || previewing"
                  @click="clearSource"
                >
                  清除
                </button>
              </div>
              <small class="restore-hint">
                支持 .sql 脚本、Navicat .nb3、SQLite 数据库文件，以及 mydb 导出的 MongoDB 备份目录。
              </small>
            </div>
          </div>

          <div class="restore-actions">
            <button
              class="button ghost compact"
              :disabled="previewing || !canStart"
              @click="loadPreview"
            >
              <Icon name="search" :size="14" />
              {{ previewing ? "正在分析…" : "预览恢复源" }}
            </button>
          </div>

          <section v-if="preview" class="restore-card">
            <header class="restore-card-head">
              <strong>{{ kindLabel(preview.kind) }}</strong>
              <span class="restore-chip">{{ formatBytes(preview.sizeBytes) }}</span>
              <span v-if="preview.statementCount !== null" class="restore-chip">
                {{ preview.statementCount }} 条语句
              </span>
              <span v-if="preview.totalRows !== null" class="restore-chip">
                {{ preview.totalRows }} 行数据
              </span>
              <span class="spacer"></span>
              <span class="restore-faint">{{ baseName(preview.path) }}</span>
            </header>
            <div v-if="preview.database || preview.schema || preview.sourceDriver" class="restore-meta">
              <span v-if="preview.sourceDriver">
                来源：{{ driverLabel(preview.sourceDriver) }}
              </span>
              <span v-if="preview.database">数据库：{{ preview.database }}</span>
              <span v-if="preview.schema">模式：{{ preview.schema }}</span>
            </div>
            <ul v-if="preview.objects.length" class="restore-objects">
              <li v-for="object in preview.objects.slice(0, 60)" :key="object.name">
                <span class="restore-object-name">{{ object.name }}</span>
                <span class="restore-faint">{{ object.kind }}</span>
                <span v-if="object.rows !== null" class="restore-faint">
                  {{ object.rows }} 行
                </span>
              </li>
            </ul>
            <p v-if="preview.objects.length > 60" class="restore-faint">
              仅显示前 60 个对象，共 {{ preview.objects.length }} 个。
            </p>
            <p
              v-for="warning in preview.warnings"
              :key="warning"
              class="restore-warning"
            >
              <Icon name="warning" :size="13" />
              {{ warning }}
            </p>
          </section>

          <section v-if="preview" class="restore-options">
            <h3>恢复选项</h3>
            <label class="restore-check">
              <input v-model="options.stopOnError" type="checkbox" :disabled="running" />
              遇到错误时停止（便于从失败位置续传）
            </label>
            <label v-if="kind === 'sql'" class="restore-check">
              <input v-model="options.useTransaction" type="checkbox" :disabled="running" />
              整个脚本放在一个事务中执行（失败自动回滚）
            </label>
            <template v-if="kind === 'mongo-dump'">
              <label class="restore-check">
                <input v-model="options.dropExisting" type="checkbox" :disabled="running" />
                恢复前清空已存在的集合
              </label>
              <label class="restore-check">
                <input v-model="options.restoreIndexes" type="checkbox" :disabled="running" />
                恢复集合索引
              </label>
              <label class="restore-check">
                <span>每批写入条数</span>
                <input
                  v-model.number="options.batchSize"
                  class="restore-number"
                  type="number"
                  min="1"
                  max="5000"
                  :disabled="running"
                />
              </label>
            </template>
          </section>

          <section v-if="isSqlite" class="restore-utility">
            <h3>SQLite 文件级备份</h3>
            <p class="restore-hint">
              用 VACUUM INTO 生成一份一致的数据库副本，可稍后作为恢复源导入。
            </p>
            <div class="restore-path-row">
              <input
                v-model="sqliteBackupPath"
                :disabled="running"
                placeholder="选择备份文件保存位置"
              />
              <button class="button ghost compact" :disabled="running" @click="pickSqliteBackupPath">
                另存为
              </button>
              <button
                class="button primary compact"
                :disabled="running || !sqliteBackupPath.trim()"
                @click="runSqliteBackup"
              >
                备份
              </button>
            </div>
            <p
              v-if="sqliteBackupResult"
              class="restore-success"
            >
              备份完成：{{ sqliteBackupResult.path }}（{{ formatBytes(sqliteBackupResult.bytes) }}）
              <button class="link-button" @click="openTarget(sqliteBackupResult.path)">
                打开位置
              </button>
            </p>
          </section>

          <section v-if="isMongo" class="restore-utility">
            <h3>导出 MongoDB 备份</h3>
            <p class="restore-hint">
              将当前连接数据库的集合导出为带清单的备份目录，可在任意 MongoDB 连接中恢复。
            </p>
            <div class="restore-path-row">
              <input
                v-model="mongoDumpDir"
                :disabled="running"
                placeholder="选择空目录用于保存备份"
              />
              <button class="button ghost compact" :disabled="running" @click="pickMongoDumpDir">
                选择目录
              </button>
              <button
                class="button primary compact"
                :disabled="running || !mongoDumpDir.trim()"
                @click="runMongoDump"
              >
                导出
              </button>
            </div>
            <p v-if="mongoDumpResult" class="restore-success">
              导出完成：{{ mongoDumpResult.collections }} 个集合 / {{ mongoDumpResult.documents }} 个文档（{{ formatBytes(mongoDumpResult.bytes) }}）
              <button class="link-button" @click="openTarget(mongoDumpResult.path)">
                打开位置
              </button>
            </p>
          </section>

          <section class="restore-run">
            <div v-if="!running" class="restore-run-row">
              <button
                class="button primary"
                :disabled="!canStart"
                @click="startRestore(null)"
              >
                <Icon name="upload" :size="14" />
                开始恢复
              </button>
              <span class="restore-faint">
                恢复期间请不要关闭应用或断开连接。
              </span>
            </div>
            <div v-else class="restore-progress">
              <div class="restore-progress-head">
                <span>{{ progress?.message ?? "准备恢复…" }}</span>
                <span v-if="progressPercent !== null">{{ progressPercent }}%</span>
              </div>
              <div class="restore-progress-track">
                <div
                  class="restore-progress-fill"
                  :class="{ indeterminate: progressPercent === null }"
                  :style="
                    progressPercent !== null
                      ? { width: `${progressPercent}%` }
                      : undefined
                  "
                ></div>
              </div>
              <div class="restore-progress-meta">
                <span v-if="progress">
                  {{ progress.index }}<template v-if="progress.total"> / {{ progress.total }}</template>
                  <template v-if="progress.object"> · {{ progress.object }}</template>
                </span>
                <span class="spacer"></span>
                <button
                  class="button ghost compact"
                  :disabled="cancelling"
                  @click="cancelRun"
                >
                  {{ cancelling ? "正在取消…" : "取消" }}
                </button>
              </div>
            </div>
          </section>

          <section v-if="summary" class="restore-result" :data-status="summary.record.status">
            <header class="restore-card-head">
              <strong>{{ statusLabel(summary.record.status) }}</strong>
              <span class="restore-chip">
                {{ summary.record.applied }}<template v-if="summary.record.total"> / {{ summary.record.total }}</template>
                条已应用
              </span>
              <span class="spacer"></span>
              <span class="restore-faint">{{ formatTime(summary.record.finishedAt) }}</span>
            </header>
            <p v-if="summary.record.error" class="restore-warning">
              <Icon name="warning" :size="13" />
              {{ summary.record.error }}
            </p>
            <p
              v-for="warning in summary.warnings"
              :key="warning"
              class="restore-warning"
            >
              <Icon name="warning" :size="13" />
              {{ warning }}
            </p>
            <p v-if="summary.record.safetyBackup" class="restore-hint">
              安全副本：{{ summary.record.safetyBackup }}
              <button class="link-button" @click="openTarget(summary.record.safetyBackup)">
                打开位置
              </button>
            </p>
            <div class="restore-result-actions">
              <button
                v-if="canResumeSummary"
                class="button primary compact"
                @click="resumeSummary"
              >
                从第 {{ (summary.record.nextIndex ?? 0) + 1 }} 条继续
              </button>
              <button class="button ghost compact" @click="summary = null">
                重新开始
              </button>
            </div>
          </section>
        </template>

        <template v-else>
          <div v-if="historyLoading" class="panel-empty">正在读取恢复历史…</div>
          <div v-else-if="!history.length" class="panel-empty">
            还没有恢复记录。完成一次恢复后会在这里保留最近 100 条记录。
          </div>
          <table v-else class="structure-table restore-table">
            <thead>
              <tr>
                <th>时间</th>
                <th>连接</th>
                <th>恢复源</th>
                <th>结果</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="record in history" :key="record.id">
                <td>{{ formatTime(record.startedAt) }}</td>
                <td>{{ record.connectionName }}</td>
                <td>
                  <div>{{ baseName(record.sourcePath) }}</div>
                  <div class="restore-faint">{{ kindLabel(record.sourceKind) }}</div>
                </td>
                <td>
                  <div :class="`restore-status-${record.status}`">
                    {{ statusLabel(record.status) }}
                    <span class="restore-faint">
                      {{ record.applied }}<template v-if="record.total"> / {{ record.total }}</template>
                    </span>
                  </div>
                  <div v-if="record.error" class="restore-faint restore-error-text">
                    {{ record.error }}
                  </div>
                  <div
                    v-for="safety in record.safetyBackup ? [record.safetyBackup] : []"
                    :key="safety"
                    class="restore-faint"
                  >
                    安全副本
                    <button class="link-button" @click="openTarget(safety)">打开</button>
                  </div>
                </td>
                <td class="restore-row-actions">
                  <button
                    v-if="record.canResume && record.sourceKind !== 'sqlite'"
                    class="button ghost compact"
                    :disabled="running || !connectionOf(record.connectionId)"
                    @click="resumeRecord(record)"
                  >
                    继续恢复
                  </button>
                  <button
                    class="button ghost compact"
                    :disabled="running"
                    @click="removeRecord(record)"
                  >
                    删除
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
          <div v-if="history.length" class="restore-history-footer">
            <button class="button ghost compact danger" :disabled="running" @click="clearHistory">
              清空历史
            </button>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.restore-modal {
  width: min(860px, calc(100vw - 48px));
  max-height: calc(100vh - 48px);
  display: flex;
  flex-direction: column;
}

.restore-toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 20px;
  border-bottom: 1px solid var(--border-subtle);
}

.restore-body {
  min-height: 260px;
  max-height: 640px;
  overflow: auto;
  padding: 12px 20px 18px;
}

.restore-banner {
  margin: 0 0 12px;
  padding: 8px 10px;
  border: 1px solid var(--warning-border, rgba(210, 153, 34, 0.35));
  border-radius: 7px;
  background: rgba(210, 153, 34, 0.1);
  color: var(--text-secondary);
  font-size: 11px;
  line-height: 1.5;
}

.restore-grid {
  display: grid;
  grid-template-columns: 220px 1fr;
  gap: 10px 14px;
  align-items: start;
}

.restore-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 11px;
  color: var(--text-secondary);
}

.restore-field > span {
  font-weight: 600;
}

.restore-field input,
.restore-field select {
  height: 28px;
}

.restore-path-row {
  display: flex;
  align-items: center;
  gap: 6px;
}

.restore-path-row input {
  flex: 1;
  min-width: 0;
}

.restore-hint {
  margin: 0;
  color: var(--faint);
  font-size: 10px;
  line-height: 1.5;
}

.restore-actions {
  display: flex;
  gap: 8px;
  margin-top: 10px;
}

.restore-card,
.restore-options,
.restore-utility,
.restore-result {
  margin-top: 12px;
  padding: 10px 12px;
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  background: var(--surface-2, rgba(255, 255, 255, 0.02));
}

.restore-card-head {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}

.restore-chip {
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--text-secondary);
  font-size: 10px;
}

.restore-faint {
  color: var(--faint);
  font-size: 10px;
}

.restore-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
  margin-top: 6px;
  color: var(--text-secondary);
  font-size: 11px;
}

.restore-objects {
  margin: 8px 0 0;
  padding: 0;
  list-style: none;
  max-height: 150px;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.restore-objects li {
  display: flex;
  gap: 10px;
  font-size: 11px;
}

.restore-object-name {
  min-width: 140px;
  font-family: var(--mono, monospace);
}

.restore-warning {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin: 6px 0 0;
  color: var(--warning, #d29922);
  font-size: 11px;
  line-height: 1.5;
}

.restore-options h3,
.restore-utility h3 {
  margin: 0 0 8px;
  font-size: 12px;
  font-weight: 600;
}

.restore-check {
  display: flex;
  align-items: center;
  gap: 7px;
  margin-bottom: 6px;
  font-size: 11px;
  color: var(--text-secondary);
}

.restore-number {
  width: 90px;
  height: 24px;
}

.restore-utility .restore-path-row {
  margin-bottom: 6px;
}

.restore-success {
  margin: 6px 0 0;
  color: var(--success, #3fb950);
  font-size: 11px;
  word-break: break-all;
}

.restore-run {
  margin-top: 14px;
}

.restore-run-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.restore-progress-head,
.restore-progress-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 11px;
  color: var(--text-secondary);
}

.restore-progress-track {
  height: 6px;
  margin: 6px 0;
  border-radius: 99px;
  background: var(--border-subtle);
  overflow: hidden;
}

.restore-progress-fill {
  height: 100%;
  border-radius: 99px;
  background: var(--accent);
  transition: width 0.2s ease;
}

.restore-progress-fill.indeterminate {
  width: 35%;
  animation: restore-indeterminate 1.2s ease-in-out infinite;
}

@keyframes restore-indeterminate {
  0% {
    transform: translateX(-100%);
  }
  100% {
    transform: translateX(300%);
  }
}

.restore-result[data-status="success"] {
  border-color: rgba(63, 185, 80, 0.4);
}

.restore-result[data-status="failed"] {
  border-color: rgba(248, 81, 73, 0.4);
}

.restore-result-actions {
  display: flex;
  gap: 8px;
  margin-top: 8px;
}

.restore-table {
  width: 100%;
}

.restore-table td {
  vertical-align: top;
  font-size: 11px;
}

.restore-row-actions {
  white-space: nowrap;
}

.restore-row-actions .button {
  margin-right: 4px;
}

.restore-status-success {
  color: var(--success, #3fb950);
}

.restore-status-failed {
  color: var(--danger, #f85149);
}

.restore-status-cancelled {
  color: var(--warning, #d29922);
}

.restore-status-running {
  color: var(--accent);
}

.restore-error-text {
  max-width: 320px;
  word-break: break-all;
}

.restore-history-footer {
  display: flex;
  justify-content: flex-end;
  margin-top: 10px;
}

.link-button {
  border: none;
  background: none;
  padding: 0;
  color: var(--accent);
  cursor: pointer;
  font-size: inherit;
}

.link-button:hover {
  text-decoration: underline;
}
</style>
