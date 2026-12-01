<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import ConfirmDialog from "./ConfirmDialog.vue";
import Icon from "./Icon.vue";
import PromptDialog from "./PromptDialog.vue";
import SqlFileTree from "./SqlFileTree.vue";
import * as api from "../lib/api";
import {
  addSqlFileBookmark,
  addSqlFileRoot,
  loadSavedSqlLibrary,
  loadSqlFileBookmarks,
  loadSqlFileRoots,
  newSavedSqlId,
  removeSqlFileBookmark,
  removeSqlFileRoot,
  saveSavedSqlLibrary,
  type SavedSqlFolder,
  type SavedSqlItem,
  type SqlFileBookmark,
  type SqlFileRoot,
} from "../lib/sql-files";
import type {
  SqlFileEntry,
  SqlFileSearchHit,
  SqlFileSearchResult,
} from "../lib/types";

const props = defineProps<{
  open: boolean;
  activeFilePath: string | null;
  activeSql: string;
  activeTitle: string;
}>();

const emit = defineEmits<{
  close: [];
  "open-file": [path: string];
  "open-saved-sql": [payload: { title: string; sql: string }];
}>();

type Tab = "files" | "search" | "library";

const tab = ref<Tab>("files");
const roots = ref<SqlFileRoot[]>([]);
const bookmarks = ref<SqlFileBookmark[]>([]);
const expanded = ref<Record<string, boolean>>({});
const loading = ref<Record<string, boolean>>({});
const childrenMap = ref<Record<string, SqlFileEntry[]>>({});
const treeError = ref("");
const lastAction = ref("");

const searchQuery = ref("");
const searching = ref(false);
const searchResult = ref<SqlFileSearchResult | null>(null);
const searchError = ref("");

const library = ref(loadSavedSqlLibrary());
const folderFilter = ref<"all" | "none" | string>("all");

type PromptKind = "folder" | "save";
const prompt = ref<{
  open: boolean;
  kind: PromptKind;
  title: string;
  message: string;
  value: string;
}>({ open: false, kind: "folder", title: "", message: "", value: "" });

const confirmState = ref<{
  open: boolean;
  title: string;
  message: string;
  action: (() => void) | null;
}>({ open: false, title: "", message: "", action: null });

const visibleItems = computed(() => {
  const filter = folderFilter.value;
  const items = [...library.value.items].sort(
    (left, right) => right.updatedAt - left.updatedAt,
  );
  if (filter === "all") return items;
  if (filter === "none") return items.filter((item) => !item.folderId);
  return items.filter((item) => item.folderId === filter);
});

const saveTargetLabel = computed(() => {
  const filter = folderFilter.value;
  const folder =
    filter !== "all" && filter !== "none"
      ? library.value.folders.find((entry) => entry.id === filter)
      : null;
  return folder ? `保存到「${folder.name}」` : "保存到未分组";
});

function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

function reset() {
  tab.value = "files";
  roots.value = loadSqlFileRoots();
  bookmarks.value = loadSqlFileBookmarks();
  expanded.value = {};
  loading.value = {};
  childrenMap.value = {};
  treeError.value = "";
  lastAction.value = "";
  searchQuery.value = "";
  searching.value = false;
  searchResult.value = null;
  searchError.value = "";
  library.value = loadSavedSqlLibrary();
  folderFilter.value = "all";
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open) return;
  if (event.key !== "Escape") return;
  if (prompt.value.open || confirmState.value.open) return;
  event.preventDefault();
  event.stopPropagation();
  emit("close");
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      reset();
      document.addEventListener("keydown", onKeydown, true);
    } else {
      document.removeEventListener("keydown", onKeydown, true);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown, true);
});

async function loadDir(path: string) {
  loading.value[path] = true;
  try {
    childrenMap.value[path] = await api.listSqlDirectory(path);
    treeError.value = "";
  } catch (reason) {
    childrenMap.value[path] = [];
    treeError.value = String(reason);
  } finally {
    loading.value[path] = false;
  }
}

async function toggleRoot(root: SqlFileRoot) {
  expanded.value[root.path] = !expanded.value[root.path];
  if (expanded.value[root.path] && !childrenMap.value[root.path]) {
    await loadDir(root.path);
  }
}

async function toggleDir(path: string) {
  expanded.value[path] = !expanded.value[path];
  if (expanded.value[path] && !childrenMap.value[path]) {
    await loadDir(path);
  }
}

async function refreshTree() {
  await Promise.all(Object.keys(childrenMap.value).map((path) => loadDir(path)));
  lastAction.value = "已刷新目录";
}

async function addRoot() {
  try {
    const chosen = await openDialog({ multiple: false, directory: true });
    if (!chosen || Array.isArray(chosen)) return;
    roots.value = addSqlFileRoot(roots.value, chosen);
    expanded.value[chosen] = true;
    await loadDir(chosen);
    lastAction.value = `已添加文件夹：${chosen}`;
  } catch (reason) {
    treeError.value = String(reason);
  }
}

function dropRoot(path: string) {
  roots.value = removeSqlFileRoot(roots.value, path);
  delete expanded.value[path];
  delete childrenMap.value[path];
  lastAction.value = "已从工作区移除文件夹（磁盘文件未删除）";
}

function openFile(path: string) {
  emit("open-file", path);
  lastAction.value = `已打开：${fileName(path)}`;
}

function bookmarkPath(path: string) {
  const before = bookmarks.value.length;
  bookmarks.value = addSqlFileBookmark(bookmarks.value, path);
  lastAction.value =
    bookmarks.value.length > before
      ? `已收藏：${fileName(path)}`
      : "该文件已在书签中";
}

function unbookmark(path: string) {
  bookmarks.value = removeSqlFileBookmark(bookmarks.value, path);
  lastAction.value = "已移除书签";
}

function bookmarkCurrent() {
  if (props.activeFilePath) bookmarkPath(props.activeFilePath);
}

async function runSearch() {
  const query = searchQuery.value.trim();
  if (!query) return;
  if (!roots.value.length) {
    searchError.value = "请先在「文件」页添加文件夹";
    searchResult.value = null;
    return;
  }
  searching.value = true;
  searchError.value = "";
  try {
    const results = await Promise.all(
      roots.value.map((root) => api.searchSqlFiles(root.path, query, 100)),
    );
    const seen = new Set<string>();
    const hits: SqlFileSearchHit[] = [];
    for (const result of results) {
      for (const hit of result.hits) {
        const key = `${hit.path}:${hit.line}`;
        if (seen.has(key)) continue;
        seen.add(key);
        hits.push(hit);
      }
    }
    searchResult.value = {
      hits: hits.slice(0, 200),
      scannedFiles: results.reduce(
        (sum, result) => sum + result.scannedFiles,
        0,
      ),
      truncated: results.some((result) => result.truncated) || hits.length > 200,
    };
  } catch (reason) {
    searchError.value = String(reason);
  } finally {
    searching.value = false;
  }
}

function persistLibrary() {
  saveSavedSqlLibrary(library.value);
}

function askFolder() {
  prompt.value = {
    open: true,
    kind: "folder",
    title: "新建文件夹",
    message: "为 SQL 库创建一个分类文件夹。",
    value: "",
  };
}

function askSaveCurrent() {
  const title = props.activeTitle.replace(/\.sql$/i, "").trim() || "未命名查询";
  prompt.value = {
    open: true,
    kind: "save",
    title: "保存到 SQL 库",
    message: saveTargetLabel.value,
    value: title,
  };
}

function handlePromptConfirm(value: string) {
  const kind = prompt.value.kind;
  prompt.value.open = false;
  if (kind === "folder") {
    const folder: SavedSqlFolder = { id: newSavedSqlId(), name: value };
    library.value.folders.push(folder);
    folderFilter.value = folder.id;
    persistLibrary();
    lastAction.value = `已创建文件夹「${value}」`;
    return;
  }
  const folderId =
    folderFilter.value !== "all" && folderFilter.value !== "none"
      ? folderFilter.value
      : null;
  const existing = library.value.items.find(
    (item) => item.title === value && item.folderId === folderId,
  );
  if (existing) {
    existing.sql = props.activeSql;
    existing.updatedAt = Date.now();
  } else {
    library.value.items.push({
      id: newSavedSqlId(),
      title: value,
      sql: props.activeSql,
      folderId,
      updatedAt: Date.now(),
    });
  }
  persistLibrary();
  lastAction.value = `已保存「${value}」到 SQL 库`;
}

function askConfirm(title: string, message: string, action: () => void) {
  confirmState.value = { open: true, title, message, action };
}

function runConfirm() {
  const action = confirmState.value.action;
  confirmState.value = { open: false, title: "", message: "", action: null };
  action?.();
}

function deleteItem(item: SavedSqlItem) {
  askConfirm("删除已保存的 SQL？", `「${item.title}」会从 SQL 库中移除，无法恢复。`, () => {
    library.value.items = library.value.items.filter(
      (entry) => entry.id !== item.id,
    );
    persistLibrary();
    lastAction.value = `已删除「${item.title}」`;
  });
}

function deleteFolder(folder: SavedSqlFolder) {
  askConfirm(
    "删除文件夹？",
    `「${folder.name}」中的 SQL 会移到未分组，不会删除。`,
    () => {
      library.value.folders = library.value.folders.filter(
        (entry) => entry.id !== folder.id,
      );
      for (const item of library.value.items) {
        if (item.folderId === folder.id) item.folderId = null;
      }
      if (folderFilter.value === folder.id) folderFilter.value = "all";
      persistLibrary();
      lastAction.value = `已删除文件夹「${folder.name}」`;
    },
  );
}

function openSaved(item: SavedSqlItem) {
  emit("open-saved-sql", { title: item.title, sql: item.sql });
  lastAction.value = `已打开「${item.title}」`;
}

function folderLabel(folderId: string | null): string {
  if (!folderId) return "未分组";
  return (
    library.value.folders.find((folder) => folder.id === folderId)?.name ??
    "未分组"
  );
}

function snippet(sql: string): string {
  const line = sql.split(/\r?\n/).find((text) => text.trim()) ?? "";
  const trimmed = line.trim();
  return trimmed.length > 80 ? `${trimmed.slice(0, 80)}…` : trimmed;
}

function formatTime(time: number): string {
  try {
    return new Date(time).toLocaleString("zh-CN", {
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return "";
  }
}
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('close')">
    <div
      class="modal sql-files-modal"
      role="dialog"
      aria-modal="true"
      aria-label="SQL 文件与 SQL 库"
    >
      <header class="modal-header">
        <div>
          <h2>SQL 文件与 SQL 库</h2>
          <p>
            浏览脚本目录、收藏常用文件、搜索内容，或把当前 SQL 存入 SQL
            库。
          </p>
        </div>
        <button class="icon-button" title="关闭" @click="emit('close')">
          <Icon name="close" />
        </button>
      </header>
      <div class="sql-files-tabs">
        <button
          class="sql-files-tab"
          :class="{ active: tab === 'files' }"
          @click="tab = 'files'"
        >
          <Icon name="list" :size="13" />
          文件
        </button>
        <button
          class="sql-files-tab"
          :class="{ active: tab === 'search' }"
          @click="tab = 'search'"
        >
          <Icon name="search" :size="13" />
          搜索
        </button>
        <button
          class="sql-files-tab"
          :class="{ active: tab === 'library' }"
          @click="tab = 'library'"
        >
          <Icon name="star" :size="13" />
          SQL 库
          <span v-if="library.items.length" class="sql-files-count">{{
            library.items.length
          }}</span>
        </button>
      </div>
      <div class="sql-files-body">
        <section v-if="tab === 'files'" class="sql-files-section-body">
          <div class="sql-files-actions">
            <button class="button ghost compact" @click="addRoot">
              <Icon name="plus" :size="13" />
              添加文件夹
            </button>
            <button
              class="button ghost compact"
              :disabled="!Object.keys(childrenMap).length"
              @click="refreshTree"
            >
              <Icon name="refresh" :size="13" />
              刷新
            </button>
            <button
              class="button ghost compact"
              :disabled="!activeFilePath"
              :title="
                activeFilePath
                  ? `收藏 ${activeFilePath}`
                  : '当前标签还没有关联磁盘文件'
              "
              @click="bookmarkCurrent"
            >
              <Icon name="star" :size="13" />
              收藏当前文件
            </button>
          </div>
          <p v-if="treeError" class="message error">{{ treeError }}</p>
          <div v-if="bookmarks.length" class="sql-files-group">
            <h3>书签</h3>
            <div
              v-for="item in bookmarks"
              :key="item.path"
              class="sql-files-row"
              role="button"
              tabindex="0"
              :title="item.path"
              @click="openFile(item.path)"
              @keydown.enter.prevent="openFile(item.path)"
            >
              <Icon name="star-filled" :size="12" />
              <span class="sql-files-name">{{ item.name }}</span>
              <span class="sql-files-path">{{ item.path }}</span>
              <button
                class="icon-button"
                title="移除书签"
                @click.stop="unbookmark(item.path)"
              >
                <Icon name="close" :size="12" />
              </button>
            </div>
          </div>
          <div class="sql-files-group">
            <h3>工作区文件夹</h3>
            <p v-if="!roots.length" class="hint">
              还没有添加文件夹。添加后可以按目录浏览 .sql 文件。
            </p>
            <div v-for="root in roots" :key="root.path" class="sql-files-root">
              <div
                class="sql-files-root-row"
                role="button"
                tabindex="0"
                :title="root.path"
                @click="toggleRoot(root)"
                @keydown.enter.prevent="toggleRoot(root)"
              >
                <Icon
                  :name="expanded[root.path] ? 'chevron-down' : 'chevron-right'"
                  :size="12"
                />
                <Icon name="list" :size="12" />
                <span class="sql-files-name">{{ root.name }}</span>
                <button
                  class="icon-button"
                  title="从工作区移除文件夹（不删除磁盘文件）"
                  @click.stop="dropRoot(root.path)"
                >
                  <Icon name="minus" :size="12" />
                </button>
              </div>
              <span
                v-if="expanded[root.path] && loading[root.path]"
                class="hint sql-files-note"
              >
                加载中…
              </span>
              <span
                v-else-if="
                  expanded[root.path] &&
                  childrenMap[root.path] &&
                  !childrenMap[root.path].length
                "
                class="hint sql-files-note"
              >
                空文件夹
              </span>
              <SqlFileTree
                v-else-if="expanded[root.path] && childrenMap[root.path]"
                :entries="childrenMap[root.path]"
                :children-map="childrenMap"
                :expanded="expanded"
                :loading="loading"
                :active-file-path="activeFilePath"
                @toggle="toggleDir"
                @open="openFile"
                @bookmark="bookmarkPath"
              />
            </div>
          </div>
        </section>
        <section v-else-if="tab === 'search'" class="sql-files-section-body">
          <div class="sql-files-search-bar">
            <input
              v-model="searchQuery"
              class="sql-files-search-input"
              placeholder="在已添加的文件夹中搜索 SQL 内容…"
              @keydown.enter.prevent="runSearch"
            />
            <button
              class="button primary compact"
              :disabled="searching || !searchQuery.trim()"
              @click="runSearch"
            >
              {{ searching ? "搜索中…" : "搜索" }}
            </button>
          </div>
          <p v-if="searchError" class="message error">{{ searchError }}</p>
          <p v-else-if="searchResult" class="hint">
            命中 {{ searchResult.hits.length }} 处 · 扫描
            {{ searchResult.scannedFiles }} 个文件
            <template v-if="searchResult.truncated"> · 结果已截断</template>
          </p>
          <div class="sql-files-hits">
            <div
              v-for="hit in searchResult?.hits ?? []"
              :key="`${hit.path}:${hit.line}`"
              class="sql-files-hit"
              role="button"
              tabindex="0"
              :title="hit.path"
              @click="openFile(hit.path)"
              @keydown.enter.prevent="openFile(hit.path)"
            >
              <div class="sql-files-hit-head">
                <span class="sql-files-name">{{ hit.name }}</span>
                <span class="sql-files-path">{{ hit.path }}</span>
                <span class="hint">第 {{ hit.line }} 行</span>
              </div>
              <code class="sql-files-hit-preview">{{ hit.preview }}</code>
            </div>
            <p
              v-if="searchResult && !searchResult.hits.length"
              class="hint"
            >
              没有匹配的内容。
            </p>
          </div>
        </section>
        <section v-else class="sql-files-section-body">
          <div class="sql-files-library-bar">
            <div class="sql-files-folders">
              <div
                class="sql-files-folder-chip"
                :class="{ active: folderFilter === 'all' }"
                role="button"
                tabindex="0"
                @click="folderFilter = 'all'"
                @keydown.enter.prevent="folderFilter = 'all'"
              >
                全部
              </div>
              <div
                class="sql-files-folder-chip"
                :class="{ active: folderFilter === 'none' }"
                role="button"
                tabindex="0"
                @click="folderFilter = 'none'"
                @keydown.enter.prevent="folderFilter = 'none'"
              >
                未分组
              </div>
              <div
                v-for="folder in library.folders"
                :key="folder.id"
                class="sql-files-folder-chip"
                :class="{ active: folderFilter === folder.id }"
                role="button"
                tabindex="0"
                @click="folderFilter = folder.id"
                @keydown.enter.prevent="folderFilter = folder.id"
              >
                <span>{{ folder.name }}</span>
                <button
                  v-if="folderFilter === folder.id"
                  class="icon-button"
                  title="删除文件夹"
                  @click.stop="deleteFolder(folder)"
                >
                  <Icon name="close" :size="11" />
                </button>
              </div>
            </div>
            <button class="button ghost compact" @click="askFolder">
              <Icon name="plus" :size="13" />
              文件夹
            </button>
          </div>
          <div class="sql-files-actions">
            <button
              class="button primary compact"
              :disabled="!activeSql.trim()"
              @click="askSaveCurrent"
            >
              <Icon name="download" :size="13" />
              保存当前 SQL
            </button>
            <span class="hint">{{ saveTargetLabel }}</span>
            <div class="spacer"></div>
            <span class="hint">{{ visibleItems.length }} 条</span>
          </div>
          <div class="sql-files-saved">
            <div
              v-for="item in visibleItems"
              :key="item.id"
              class="sql-files-saved-item"
              role="button"
              tabindex="0"
              @click="openSaved(item)"
              @keydown.enter.prevent="openSaved(item)"
            >
              <div class="sql-files-saved-main">
                <span class="sql-files-name">{{ item.title }}</span>
                <span class="hint">
                  {{ folderLabel(item.folderId) }} · {{ formatTime(item.updatedAt) }}
                </span>
                <code class="sql-files-saved-preview">{{
                  snippet(item.sql)
                }}</code>
              </div>
              <button
                class="icon-button"
                title="删除已保存的 SQL"
                @click.stop="deleteItem(item)"
              >
                <Icon name="trash" :size="12" />
              </button>
            </div>
            <p v-if="!visibleItems.length" class="hint">
              这个分类还没有保存的 SQL。点「保存当前 SQL」把编辑器内容存入
              SQL 库。
            </p>
          </div>
        </section>
      </div>
      <footer class="modal-footer">
        <span class="hint">
          {{
            lastAction ||
            "文件面板不会修改磁盘内容；打开文件会新建或切换到对应查询标签。"
          }}
        </span>
        <div class="spacer"></div>
        <button class="button ghost" @click="emit('close')">关闭</button>
      </footer>
      <PromptDialog
        :open="prompt.open"
        :title="prompt.title"
        :message="prompt.message"
        :value="prompt.value"
        :confirm-text="prompt.kind === 'save' ? '保存' : '创建'"
        @confirm="handlePromptConfirm"
        @cancel="prompt.open = false"
      />
      <ConfirmDialog
        :open="confirmState.open"
        :title="confirmState.title"
        :message="confirmState.message"
        confirm-text="删除"
        danger
        @confirm="runConfirm"
        @cancel="confirmState.open = false"
      />
    </div>
  </div>
</template>

<style scoped>
.sql-files-modal {
  width: min(880px, 94vw);
  display: flex;
  flex-direction: column;
  max-height: min(720px, 86vh);
}

.sql-files-tabs {
  display: flex;
  gap: 4px;
  padding: 0 18px;
  border-bottom: 1px solid var(--border);
}

.sql-files-tab {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 8px 10px;
  border: none;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--muted);
  font-size: 12px;
  cursor: pointer;
}

.sql-files-tab:hover {
  color: var(--text);
}

.sql-files-tab.active {
  border-bottom-color: var(--accent-solid);
  color: var(--text);
}

.sql-files-count {
  min-width: 16px;
  padding: 0 4px;
  border-radius: 8px;
  background: var(--surface-3, rgba(255, 255, 255, 0.08));
  color: var(--muted);
  font-size: 10px;
  text-align: center;
}

.sql-files-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 10px 18px 4px;
}

.sql-files-section-body {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 0;
}

.sql-files-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.sql-files-group {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.sql-files-group h3 {
  margin: 4px 0;
  color: var(--muted);
  font-size: 11px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.sql-files-row,
.sql-files-root-row {
  display: flex;
  align-items: center;
  gap: 6px;
  min-height: 28px;
  padding: 0 8px;
  border-radius: 5px;
  color: var(--text);
  font-size: 12px;
  cursor: pointer;
  user-select: none;
}

.sql-files-row:hover,
.sql-files-root-row:hover {
  background: var(--hover, rgba(255, 255, 255, 0.06));
}

.sql-files-name {
  flex-shrink: 0;
  font-weight: 500;
}

.sql-files-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--muted);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sql-files-note {
  padding: 2px 8px;
  font-size: 11px;
}

.sql-files-root {
  display: flex;
  flex-direction: column;
}

.sql-files-search-bar {
  display: flex;
  gap: 8px;
}

.sql-files-search-input {
  flex: 1;
}

.sql-files-hits {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.sql-files-hit {
  padding: 6px 8px;
  border: 1px solid var(--border);
  border-radius: 6px;
  cursor: pointer;
}

.sql-files-hit:hover {
  border-color: var(--border-strong);
  background: var(--hover, rgba(255, 255, 255, 0.04));
}

.sql-files-hit-head {
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.sql-files-hit-preview {
  display: block;
  margin-top: 2px;
  overflow: hidden;
  color: var(--muted);
  font-family: var(--font-mono);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sql-files-library-bar {
  display: flex;
  align-items: center;
  gap: 8px;
}

.sql-files-folders {
  display: flex;
  flex: 1;
  gap: 4px;
  overflow-x: auto;
  padding-bottom: 2px;
}

.sql-files-folder-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  border: 1px solid var(--border);
  border-radius: 999px;
  color: var(--muted);
  font-size: 11px;
  white-space: nowrap;
  cursor: pointer;
}

.sql-files-folder-chip:hover {
  color: var(--text);
}

.sql-files-folder-chip.active {
  border-color: var(--accent-solid);
  background: var(--accent-soft);
  color: var(--text);
}

.sql-files-saved {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.sql-files-saved-item {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 6px 8px;
  border: 1px solid var(--border);
  border-radius: 6px;
  cursor: pointer;
}

.sql-files-saved-item:hover {
  border-color: var(--border-strong);
  background: var(--hover, rgba(255, 255, 255, 0.04));
}

.sql-files-saved-main {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  gap: 2px;
}

.sql-files-saved-preview {
  overflow: hidden;
  color: var(--muted);
  font-family: var(--font-mono);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
