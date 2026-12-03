<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import Icon from "./Icon.vue";
import ObjectCategoryGroups from "./ObjectCategoryGroups.vue";
import { writeClipboard } from "../lib/clipboard";
import {
  loadPins,
  makePinnedObject,
  pinsForScope,
  savePins,
  togglePinned,
  type PinnedObject,
} from "../lib/object-pins";
import type { Driver, TableInfo } from "../lib/types";

const props = defineProps<{
  connectionId: string;
  driver: Driver;
  flavor?: string;
  tables: TableInfo[];
  databases: string[];
  activeDatabase: string | null;
  schemas: string[];
  activeSchema: string | null;
  databaseCounts?: Record<string, number>;
  loading: boolean;
  activeTable: string | null;
  collapsed?: boolean;
  locateReason?: string;
  locateScope?: boolean;
  readOnly?: boolean;
  connectionName?: string;
  production?: boolean;
}>();

const emit = defineEmits<{
  toggle: [];
  select: [table: TableInfo];
  "select-structure": [table: TableInfo];
  "select-index": [table: TableInfo];
  "open-new-tab": [table: TableInfo];
  "import-data": [table: TableInfo];
  "generate-data": [table: TableInfo];
  "view-definition": [table: TableInfo];
  "create-namespace": [kind: "database" | "schema"];
  "drop-namespace": [kind: "database" | "schema", name: string];
  "select-database": [database: string];
  "select-schema": [schema: string];
  refresh: [];
  create: [];
  "generate-sql": [payload: { sql: string; title: string }];
  "export-database": [payload?: { kind: "database" | "schema"; name: string }];
  "create-object": [kind: "view" | "procedure" | "function" | "trigger"];
}>();

const search = ref("");
const expandedDatabase = ref<string | null>(null);
const collapsedSchemas = reactive<Record<string, boolean>>({});
const collapseNonce = ref(0);
const locateNonce = ref(0);
const locateTarget = ref<string | null>(null);
let locateTimer = 0;
const nodeMenu = ref<{
  x: number;
  y: number;
  kind: "database" | "schema";
  name: string;
} | null>(null);
const toast = ref("");
let toastTimer = 0;
const pins = ref<PinnedObject[]>(loadPins());
const scopePins = computed(() =>
  pinsForScope(pins.value, props.connectionId, props.activeDatabase, props.activeSchema),
);

const isPostgres = computed(() => props.driver === "postgres");

const categoryKey = computed(
  () =>
    `${props.connectionId}:${props.activeDatabase ?? ""}:${
      props.activeSchema ?? ""
    }`,
);

function toggleDatabase(database: string) {
  if (database !== props.activeDatabase) {
    expandedDatabase.value = database;
    emit("select-database", database);
    return;
  }
  expandedDatabase.value =
    expandedDatabase.value === database ? null : database;
}

function schemaExpanded(schema: string): boolean {
  return schema === props.activeSchema && !collapsedSchemas[schema];
}

function onSchemaClick(schema: string) {
  if (schema !== props.activeSchema) {
    emit("select-schema", schema);
    return;
  }
  collapsedSchemas[schema] = !collapsedSchemas[schema];
}

function flashToast(message: string) {
  toast.value = message;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = "";
  }, 1800);
}

function handleTogglePin(table: TableInfo) {
  const candidate = makePinnedObject(
    props.connectionId,
    props.activeDatabase,
    props.activeSchema,
    table.kind,
    table.name,
  );
  const result = togglePinned(pins.value, candidate);
  if (result.limitReached) {
    flashToast("最多置顶 50 个对象");
    return;
  }
  pins.value = result.items;
  savePins(result.items);
  flashToast(
    result.pinned ? `已置顶 ${table.name}` : `已取消置顶 ${table.name}`,
  );
}

function collapseAllObjects() {
  if (props.databases.length && props.activeDatabase) {
    expandedDatabase.value = props.activeDatabase;
  } else {
    expandedDatabase.value = null;
  }
  for (const schema of props.schemas) {
    collapsedSchemas[schema] = schema !== props.activeSchema;
  }
  collapseNonce.value += 1;
  flashToast("已折叠全部对象");
}

defineExpose({ locateActiveObject });

function locateCurrentScope() {
  if (props.activeDatabase) {
    expandedDatabase.value = props.activeDatabase;
  }
  if (isPostgres.value && props.activeSchema) {
    delete collapsedSchemas[props.activeSchema];
  }
  void nextTick(() => {
    const element = document.querySelector<HTMLElement>(
      isPostgres.value && props.activeSchema
        ? ".tree-schema-row.active"
        : ".tree-database-header.active",
    );
    element?.scrollIntoView({ block: "nearest" });
    element?.focus({ preventScroll: true });
  });
}

function locateActiveObject() {
  if (props.locateReason) {
    flashToast(props.locateReason);
    return;
  }
  if (!props.activeTable) {
    if (props.locateScope) {
      locateCurrentScope();
      return;
    }
    flashToast("当前没有可定位的对象");
    return;
  }
  if (search.value) search.value = "";
  if (props.activeDatabase) {
    expandedDatabase.value = props.activeDatabase;
  }
  if (isPostgres.value && props.activeSchema) {
    delete collapsedSchemas[props.activeSchema];
  }
  locateTarget.value = props.activeTable;
  locateNonce.value += 1;
  window.clearTimeout(locateTimer);
  locateTimer = window.setTimeout(() => {
    locateTarget.value = null;
  }, 1800);
}

function openNodeMenu(
  event: MouseEvent,
  kind: "database" | "schema",
  name: string,
) {
  event.preventDefault();
  event.stopPropagation();
  nodeMenu.value = {
    x: Math.max(8, Math.min(event.clientX, window.innerWidth - 220)),
    y: Math.max(8, Math.min(event.clientY, window.innerHeight - 430)),
    kind,
    name,
  };
}

function closeNodeMenu() {
  nodeMenu.value = null;
}

function nodeMenuSwitch() {
  const menu = nodeMenu.value;
  closeNodeMenu();
  if (!menu) return;
  if (menu.kind === "database") {
    emit("select-database", menu.name);
  } else {
    emit("select-schema", menu.name);
  }
}

function nodeMenuCreate() {
  closeNodeMenu();
  emit("create");
}

function nodeMenuCreateObject(
  kind: "view" | "procedure" | "function" | "trigger",
) {
  closeNodeMenu();
  emit("create-object", kind);
}

function nodeMenuRefresh() {
  closeNodeMenu();
  emit("refresh");
}

function nodeMenuCreateNamespace() {
  const menu = nodeMenu.value;
  closeNodeMenu();
  if (!menu) return;
  emit("create-namespace", menu.kind);
}

function nodeMenuDropNamespace() {
  const menu = nodeMenu.value;
  closeNodeMenu();
  if (!menu) return;
  emit("drop-namespace", menu.kind, menu.name);
}

function systemNamespace(menu: { kind: "database" | "schema"; name: string }): boolean {
  if (menu.kind === "database") {
    const system = ["information_schema", "mysql", "performance_schema", "sys"];
    if (props.flavor === "oceanbase") system.push("oceanbase", "__recyclebin");
    if (props.flavor === "tidb") system.push("metrics_schema", "inspection_schema");
    return props.driver === "mysql" && system.includes(menu.name.toLowerCase());
  }
  if (props.driver !== "postgres") return true;
  const lower = menu.name.toLowerCase();
  const openGaussFamily = ["opengauss", "gaussdb", "vastbase", "mogdb", "panweidb", "gbase8c"];
  const openGaussSchemas = [
    "blockchain",
    "cstore",
    "db4ai",
    "dbe_perf",
    "dbe_pldebugger",
    "dbe_sql_util",
    "dbe_utility",
    "m_schema",
    "pkg_service",
    "snapshot",
    "sqladvisor",
  ];
  return (
    lower === "pg_catalog" ||
    lower === "information_schema" ||
    lower === "pg_toast" ||
    lower.startsWith("pg_temp_") ||
    lower.startsWith("pg_toast_temp_") ||
    (openGaussFamily.includes(props.flavor ?? "") && openGaussSchemas.includes(lower))
  );
}

function canDropNamespace(menu: { kind: "database" | "schema"; name: string }): boolean {
  if (props.readOnly) return false;
  if (systemNamespace(menu)) return false;
  if (
    menu.kind === "database" &&
    props.driver === "postgres" &&
    menu.name === props.activeDatabase
  ) {
    return false;
  }
  return true;
}

function nodeMenuExportDatabase() {
  const menu = nodeMenu.value;
  closeNodeMenu();
  if (!menu) return;
  emit("export-database", { kind: menu.kind, name: menu.name });
}

function exportCurrentScope() {
  if (isPostgres.value && props.activeSchema) {
    emit("export-database", {
      kind: "schema",
      name: props.activeSchema,
    });
  } else if (props.activeDatabase) {
    emit("export-database", {
      kind: "database",
      name: props.activeDatabase,
    });
  } else {
    emit("export-database");
  }
}

async function nodeMenuCopyName() {
  const menu = nodeMenu.value;
  closeNodeMenu();
  if (!menu) return;
  try {
    await writeClipboard(menu.name);
    flashToast("已复制名称");
  } catch {
    flashToast("复制失败");
  }
}

function onWindowClick() {
  closeNodeMenu();
}

function onWindowKey(event: KeyboardEvent) {
  if (event.key === "Escape") closeNodeMenu();
}

function onTreeKeydown(event: KeyboardEvent) {
  const list = event.currentTarget as HTMLElement;
  const target = event.target as HTMLElement;
  if (!target.matches("[data-tree-nav]")) return;
  const nodes = Array.from(
    list.querySelectorAll<HTMLElement>("[data-tree-nav]"),
  ).filter((node) => node.offsetParent !== null);
  const index = nodes.indexOf(target);
  if (index < 0) return;

  switch (event.key) {
    case "ArrowDown":
      event.preventDefault();
      nodes[(index + 1) % nodes.length]?.focus();
      break;
    case "ArrowUp":
      event.preventDefault();
      nodes[(index - 1 + nodes.length) % nodes.length]?.focus();
      break;
    case "Home":
      event.preventDefault();
      nodes[0]?.focus();
      break;
    case "End":
      event.preventDefault();
      nodes[nodes.length - 1]?.focus();
      break;
    case "ArrowRight":
      event.preventDefault();
      target.click();
      break;
    case "ArrowLeft": {
      event.preventDefault();
      if (target.getAttribute("aria-expanded") === "true") {
        target.click();
      } else {
        const parent = target.parentElement?.closest("[data-tree-nav]");
        if (parent instanceof HTMLElement && parent !== target) {
          parent.focus();
        }
      }
      break;
    }
    case "Enter": {
      event.preventDefault();
      const openButton = target.querySelector<HTMLElement>(".tree-open");
      if (openButton) openButton.click();
      else target.click();
      break;
    }
    default:
      return;
  }

  if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) {
    const active = document.activeElement;
    if (active instanceof HTMLElement) {
      active.scrollIntoView({ block: "nearest" });
    }
  }
}

onMounted(() => {
  window.addEventListener("click", onWindowClick);
  window.addEventListener("keydown", onWindowKey);
  window.addEventListener("resize", closeNodeMenu);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", onWindowClick);
  window.removeEventListener("keydown", onWindowKey);
  window.removeEventListener("resize", closeNodeMenu);
  window.clearTimeout(toastTimer);
  window.clearTimeout(locateTimer);
});

watch(
  () => props.activeDatabase,
  (database) => {
    if (database) {
      expandedDatabase.value = database;
    }
  },
  { immediate: true },
);

watch(
  () => props.activeSchema,
  (schema) => {
    if (schema) {
      delete collapsedSchemas[schema];
    }
  },
);

watch(
  () => props.connectionId,
  () => {
    expandedDatabase.value = props.activeDatabase;
    search.value = "";
  },
);

watch(
  () => [props.activeDatabase, props.activeSchema],
  () => {
    search.value = "";
  },
);
</script>

<template>
  <aside class="object-browser" :class="{ collapsed }">
    <div v-if="collapsed" class="object-rail">
      <button
        class="icon-button"
        title="展开对象树"
        aria-label="展开对象树"
        @click="emit('toggle')"
      >
        <Icon name="chevron-right" :size="14" />
      </button>
      <span class="object-rail-label">对象</span>
    </div>
    <header class="panel-header">
      <span>对象</span>
      <div class="panel-actions">
        <button
          class="icon-button"
          title="定位当前对象"
          aria-label="定位当前对象"
          @click="locateActiveObject"
        >
          <Icon name="target" />
        </button>
        <button
          class="icon-button"
          title="全部折叠"
          aria-label="折叠全部对象"
          @click="collapseAllObjects"
        >
          <Icon name="collapse" />
        </button>
        <button
          class="icon-button"
          title="导出数据库 SQL"
          aria-label="导出数据库 SQL"
          @click="exportCurrentScope"
        >
          <Icon name="download" />
        </button>
        <button
          class="icon-button"
          title="新建表"
          aria-label="新建表"
          @click="emit('create')"
        >
          <Icon name="plus" />
        </button>
        <button
          class="icon-button"
          title="刷新对象列表"
          aria-label="刷新对象列表"
          @click="emit('refresh')"
        >
          <Icon name="refresh" />
        </button>
      </div>
    </header>
    <div class="object-search">
      <Icon name="search" :size="14" />
      <input
        v-model="search"
        placeholder="搜索对象…"
        @keydown.esc="search = ''"
      />
      <button
        v-if="search"
        class="icon-button search-clear"
        title="清空搜索"
        aria-label="清空搜索"
        @click="search = ''"
      >
        <Icon name="close" :size="12" />
      </button>
    </div>
    <div class="object-list" @keydown="onTreeKeydown">
      <div v-if="loading && !databases.length" class="panel-empty">
        <span class="spinner"></span>
        加载中…
      </div>

      <template v-else-if="databases.length">
        <div
          v-for="database in databases"
          :key="database"
          class="tree-database"
        >
          <button
            class="object-group-header tree-database-header"
            data-tree-nav
            :aria-expanded="expandedDatabase === database"
            :class="{ active: database === activeDatabase }"
            :title="
              database === activeDatabase
                ? '展开或收起当前数据库'
                : `切换到数据库 ${database}`
            "
            @click="toggleDatabase(database)"
            @contextmenu.prevent.stop="
              openNodeMenu($event, 'database', database)
            "
          >
            <Icon
              :name="
                expandedDatabase === database
                  ? 'chevron-down'
                  : 'chevron-right'
              "
              :size="12"
            />
            <Icon class="object-kind" name="database" :size="14" />
            <span class="tree-database-name">{{ database }}</span>
            <span
              v-if="databaseCounts && databaseCounts[database] !== undefined"
              class="group-count"
            >
              {{ databaseCounts[database] }}
            </span>
            <span
              v-else-if="database === activeDatabase"
              class="group-count"
            >
              {{ tables.length }}
            </span>
            <span
              v-if="database === activeDatabase"
              class="database-active"
            >
              当前
            </span>
          </button>

          <div
            v-if="
              database === activeDatabase &&
              expandedDatabase === database
            "
            class="tree-database-body"
          >
            <div v-if="loading" class="tree-hint">加载中…</div>

            <template v-if="isPostgres && schemas.length">
              <div class="tree-schema-section">
                <div class="object-group-header tree-schema-heading">
                  <Icon name="structure" :size="13" />
                  <span>模式</span>
                  <span class="group-count">{{ schemas.length }}</span>
                </div>
                <div
                  v-for="schema in schemas"
                  :key="schema"
                  class="tree-schema"
                >
                  <div
                    class="object-item tree-schema-row"
                    data-tree-nav
                    :aria-expanded="schemaExpanded(schema)"
                    :class="{ active: schema === activeSchema }"
                    role="button"
                    tabindex="0"
                    :title="
                      schema === activeSchema
                        ? '展开或收起当前模式'
                        : `切换到模式 ${schema}`
                    "
                    @click="onSchemaClick(schema)"
                    @contextmenu.prevent.stop="
                      openNodeMenu($event, 'schema', schema)
                    "
                  >
                    <Icon
                      class="tree-chevron"
                      :name="
                        schemaExpanded(schema)
                          ? 'chevron-down'
                          : 'chevron-right'
                      "
                      :size="12"
                    />
                    <Icon
                      class="object-kind"
                      name="structure"
                      :size="14"
                    />
                    <span class="object-name">{{ schema }}</span>
                    <span
                      v-if="schema === activeSchema"
                      class="database-active"
                    >
                      当前
                    </span>
                  </div>

                  <div
                    v-if="schemaExpanded(schema)"
                    class="tree-schema-body"
                  >
                    <ObjectCategoryGroups
                      :key="categoryKey"
                      :connection-id="connectionId"
                      :read-only="readOnly"
                      :connection-name="connectionName"
                      :production="production"
                      :driver="driver"
                      :tables="tables"
                      :search="search"
                      :active-table="activeTable"
                      :pinned="scopePins"
                      :locate-target="locateTarget"
                      :locate-nonce="locateNonce"
                      :collapse-nonce="collapseNonce"
                      :database="database"
                      :schema="schema"
                      @select="emit('select', $event)"
                      @select-structure="emit('select-structure', $event)"
                      @select-index="emit('select-index', $event)"
                      @open-new-tab="emit('open-new-tab', $event)"
                      @import-data="emit('import-data', $event)"
                      @generate-data="emit('generate-data', $event)"
                      @view-definition="emit('view-definition', $event)"
                      @toggle-pin="handleTogglePin"
                      @create="emit('create')"
                      @refresh="emit('refresh')"
                      @generate-sql="emit('generate-sql', $event)"
                    />
                  </div>
                </div>
              </div>
            </template>

            <ObjectCategoryGroups
              v-else
              :key="categoryKey"
              :connection-id="connectionId"
                      :read-only="readOnly"
              :connection-name="connectionName"
              :production="production"
              :driver="driver"
              :tables="tables"
              :search="search"
              :active-table="activeTable"
              :pinned="scopePins"
              :locate-target="locateTarget"
              :locate-nonce="locateNonce"
              :collapse-nonce="collapseNonce"
              :database="database"
              @select="emit('select', $event)"
              @select-structure="emit('select-structure', $event)"
              @select-index="emit('select-index', $event)"
              @open-new-tab="emit('open-new-tab', $event)"
              @import-data="emit('import-data', $event)"
                      @generate-data="emit('generate-data', $event)"
                      @view-definition="emit('view-definition', $event)"
              @toggle-pin="handleTogglePin"
              @create="emit('create')"
              @refresh="emit('refresh')"
              @generate-sql="emit('generate-sql', $event)"
            />
          </div>
        </div>
      </template>

      <template v-else>
        <ObjectCategoryGroups
          :key="categoryKey"
          :connection-id="connectionId"
                      :read-only="readOnly"
          :connection-name="connectionName"
          :production="production"
          :driver="driver"
          :tables="tables"
          :search="search"
          :active-table="activeTable"
          :pinned="scopePins"
          :locate-target="locateTarget"
          :locate-nonce="locateNonce"
          :collapse-nonce="collapseNonce"
          :database="activeDatabase ?? 'main'"
          @select="emit('select', $event)"
          @select-structure="emit('select-structure', $event)"
          @select-index="emit('select-index', $event)"
          @open-new-tab="emit('open-new-tab', $event)"
          @import-data="emit('import-data', $event)"
                      @generate-data="emit('generate-data', $event)"
                      @view-definition="emit('view-definition', $event)"
          @toggle-pin="handleTogglePin"
          @create="emit('create')"
          @refresh="emit('refresh')"
          @generate-sql="emit('generate-sql', $event)"
        />
      </template>
    </div>
  </aside>

  <div
    v-if="nodeMenu"
    class="context-menu object-context-menu"
    role="menu"
    :style="{
      left: `${nodeMenu.x}px`,
      top: `${nodeMenu.y}px`,
    }"
    @click.stop
  >
    <button
      class="context-menu-item"
      role="menuitem"
      :disabled="
        nodeMenu.kind === 'database'
          ? nodeMenu.name === activeDatabase
          : nodeMenu.name === activeSchema
      "
      @click="nodeMenuSwitch"
    >
      <Icon name="database" :size="14" />
      <span>
        {{
          nodeMenu.kind === "database"
            ? "切换到此数据库"
            : "切换到此模式"
        }}
      </span>
    </button>
    <button
      v-if="nodeMenu.kind === 'database'"
      class="context-menu-item"
      role="menuitem"
      :disabled="readOnly"
      :title="readOnly ? '当前连接为只读' : undefined"
      @click="nodeMenuCreateNamespace"
    >
      <Icon name="plus" :size="14" />
      <span>新建数据库…</span>
    </button>
    <button
      v-if="nodeMenu.kind === 'schema' && driver === 'postgres'"
      class="context-menu-item"
      role="menuitem"
      :disabled="readOnly"
      :title="readOnly ? '当前连接为只读' : undefined"
      @click="nodeMenuCreateNamespace"
    >
      <Icon name="plus" :size="14" />
      <span>新建模式…</span>
    </button>
    <button
      class="context-menu-item danger"
      role="menuitem"
      :disabled="!canDropNamespace(nodeMenu)"
      :title="
        readOnly
          ? '当前连接为只读'
          : systemNamespace(nodeMenu)
            ? '系统对象不能删除'
            : nodeMenu.kind === 'database' && driver === 'postgres' && nodeMenu.name === activeDatabase
              ? '不能删除当前正在连接的数据库'
              : undefined
      "
      @click="nodeMenuDropNamespace"
    >
      <Icon name="trash" :size="14" />
      <span>
        {{
          nodeMenu.kind === "database" ? "删除数据库…" : "删除模式…"
        }}
      </span>
    </button>
    <div class="context-separator"></div>
    <button
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuCreate"
    >
      <Icon name="plus" :size="14" />
      <span>新建表</span>
    </button>
    <button
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuCreateObject('view')"
    >
      <Icon name="view" :size="14" />
      <span>新建视图…</span>
    </button>
    <button
      v-if="driver === 'mysql' || driver === 'postgres'"
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuCreateObject('procedure')"
    >
      <Icon name="code" :size="14" />
      <span>新建存储过程…</span>
    </button>
    <button
      v-if="driver === 'mysql' || driver === 'postgres'"
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuCreateObject('function')"
    >
      <Icon name="code" :size="14" />
      <span>新建函数…</span>
    </button>
    <button
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuCreateObject('trigger')"
    >
      <Icon name="bolt" :size="14" />
      <span>新建触发器…</span>
    </button>
    <div class="context-separator"></div>
    <button
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuExportDatabase"
    >
      <Icon name="download" :size="14" />
      <span>导出 SQL…</span>
    </button>
    <button
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuRefresh"
    >
      <Icon name="refresh" :size="14" />
      <span>刷新对象</span>
    </button>
    <button
      class="context-menu-item"
      role="menuitem"
      @click="nodeMenuCopyName"
    >
      <Icon name="copy" :size="14" />
      <span>复制名称</span>
    </button>
  </div>

  <div v-if="toast" class="grid-toast" role="status" aria-live="polite">
    {{ toast }}
  </div>
</template>
