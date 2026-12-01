<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import Icon from "./Icon.vue";
import { formatDuration } from "../lib/info-format";
import type {
  UnsavedRunningQueryItem,
  UnsavedSqlFileItem,
  UnsavedTableDataItem,
  UnsavedTransactionItem,
  UnsavedWorkCounts,
} from "../lib/types";

const props = defineProps<{
  open: boolean;
  transactions: UnsavedTransactionItem[];
  tableData: UnsavedTableDataItem[];
  sqlFiles: UnsavedSqlFileItem[];
  running: UnsavedRunningQueryItem[];
  counts: UnsavedWorkCounts;
  total: number;
  truncated: boolean;
  busyKey: string | null;
  errors: Record<string, string>;
  /// Another dialog (e.g. a confirmation) is layered on top.
  suspended?: boolean;
}>();

const emit = defineEmits<{
  close: [];
  refresh: [];
  focus: [kind: "transaction" | "table" | "sql-file" | "running", tabId: string];
  "commit-transaction": [tabId: string];
  "rollback-transaction": [tabId: string];
  "submit-table": [tabId: string];
  "discard-table": [tabId: string];
  "save-file": [tabId: string];
  "stop-query": [tabId: string];
}>();

const modalRef = ref<HTMLElement | null>(null);
const closeRef = ref<HTMLButtonElement | null>(null);
const now = ref(Date.now());
let tickTimer = 0;

const isEmpty = computed(() => props.total === 0);

function itemKey(kind: string, tabId: string): string {
  return `${kind}:${tabId}`;
}

function busy(kind: string, tabId: string): boolean {
  return props.busyKey === itemKey(kind, tabId);
}

function errorOf(kind: string, tabId: string): string {
  return props.errors[itemKey(kind, tabId)] ?? "";
}

function durationLabel(startedAt: number | null): string {
  if (!startedAt) return "—";
  return formatDuration(Math.max(0, Math.round((now.value - startedAt) / 1000)));
}

function transactionBusy(item: UnsavedTransactionItem): boolean {
  return busy("transaction", item.tabId) || item.busy;
}

function submitDisabledReason(item: UnsavedTableDataItem): string {
  if (busy("table", item.tabId)) return "正在提交…";
  if (item.submitBlockedReason) return item.submitBlockedReason;
  return "";
}

function stopDisabledReason(item: UnsavedRunningQueryItem): string {
  if (busy("running", item.tabId)) return "正在停止…";
  if (item.stopping) return "正在停止…";
  if (!item.cancellable) return "该操作不支持停止";
  return "";
}

function focusables(): HTMLElement[] {
  const modal = modalRef.value;
  if (!modal) return [];
  return Array.from(
    modal.querySelectorAll<HTMLElement>(
      'button:not(:disabled), [href], [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((item) => item.offsetParent !== null);
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open || props.suspended) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    emit("close");
    return;
  }
  if (event.key !== "Tab") return;
  const items = focusables();
  if (!items.length) return;
  const first = items[0];
  const last = items[items.length - 1];
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}

watch(
  () => props.open,
  async (open) => {
    if (open) {
      now.value = Date.now();
      window.clearInterval(tickTimer);
      tickTimer = window.setInterval(() => {
        now.value = Date.now();
      }, 1_000);
      document.addEventListener("keydown", onKeydown, true);
      await nextTick();
      closeRef.value?.focus();
    } else {
      window.clearInterval(tickTimer);
      tickTimer = 0;
      document.removeEventListener("keydown", onKeydown, true);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  window.clearInterval(tickTimer);
  document.removeEventListener("keydown", onKeydown, true);
});
</script>

<template>
  <div
    v-if="open"
    class="modal-backdrop"
    @click.self="!suspended && emit('close')"
  >
    <div
      ref="modalRef"
      class="modal unsaved-work-modal"
      role="dialog"
      aria-modal="true"
      aria-label="未提交工作"
    >
      <div class="modal-header unsaved-work-header">
        <div>
          <h2>未提交工作</h2>
          <p>
            {{ counts.transactions }} 个事务 ·
            {{ counts.tableData }} 张表待提交 ·
            {{ counts.sqlFiles }} 个文件未保存 ·
            {{ counts.running }} 个查询运行中
          </p>
        </div>
        <button
          ref="closeRef"
          class="icon-button"
          title="关闭"
          aria-label="关闭"
          @click="emit('close')"
        >
          <Icon name="close" :size="14" />
        </button>
      </div>

      <div class="unsaved-work-body">
        <div v-if="isEmpty" class="panel-empty">
          当前没有未提交的工作。
        </div>

        <section v-if="transactions.length" class="unsaved-group">
          <h3>
            手动事务
            <span class="unsaved-group-count">{{ counts.transactions }}</span>
          </h3>
          <article
            v-for="item in transactions"
            :key="`transaction-${item.tabId}`"
            class="unsaved-item"
          >
            <div class="unsaved-item-main">
              <span class="unsaved-badge warning">未提交</span>
              <strong class="unsaved-item-title" :title="item.title">
                {{ item.title }}
              </strong>
              <span class="unsaved-item-meta">
                {{ item.connectionName }}
                <template v-if="item.scope"> · {{ item.scope }}</template>
              </span>
              <span class="unsaved-item-meta">
                持续 {{ durationLabel(item.startedAt) }}
              </span>
              <span v-if="item.busy" class="unsaved-item-meta">处理中…</span>
            </div>
            <div class="unsaved-item-actions">
              <button
                class="button ghost compact"
                :disabled="transactionBusy(item)"
                @click="emit('focus', 'transaction', item.tabId)"
              >
                跳转
              </button>
              <button
                class="button primary compact"
                :disabled="transactionBusy(item)"
                @click="emit('commit-transaction', item.tabId)"
              >
                提交
              </button>
              <button
                class="button danger-ghost compact"
                :disabled="transactionBusy(item)"
                @click="emit('rollback-transaction', item.tabId)"
              >
                回滚
              </button>
            </div>
            <p v-if="errorOf('transaction', item.tabId)" class="unsaved-item-error">
              {{ errorOf("transaction", item.tabId) }}
            </p>
          </article>
        </section>

        <section v-if="tableData.length" class="unsaved-group">
          <h3>
            表数据待提交
            <span class="unsaved-group-count">{{ counts.tableData }}</span>
          </h3>
          <article
            v-for="item in tableData"
            :key="`table-${item.tabId}`"
            class="unsaved-item"
          >
            <div class="unsaved-item-main">
              <span class="unsaved-badge warning">待提交</span>
              <strong class="unsaved-item-title" :title="item.title">
                {{ item.title }}
              </strong>
              <span class="unsaved-item-meta">
                {{ item.connectionName }}
                <template v-if="item.scope"> · {{ item.scope }}</template>
              </span>
              <span class="unsaved-item-meta">{{ item.count }} 项待提交</span>
            </div>
            <div class="unsaved-item-actions">
              <button
                class="button ghost compact"
                :disabled="busy('table', item.tabId)"
                @click="emit('focus', 'table', item.tabId)"
              >
                跳转
              </button>
              <button
                class="button primary compact"
                :disabled="Boolean(submitDisabledReason(item))"
                :title="submitDisabledReason(item) || undefined"
                @click="emit('submit-table', item.tabId)"
              >
                {{ busy("table", item.tabId) ? "提交中…" : "提交" }}
              </button>
              <button
                class="button danger-ghost compact"
                :disabled="busy('table', item.tabId)"
                @click="emit('discard-table', item.tabId)"
              >
                放弃
              </button>
            </div>
            <p v-if="submitDisabledReason(item)" class="unsaved-item-note">
              {{ submitDisabledReason(item) }}
            </p>
            <p v-if="errorOf('table', item.tabId)" class="unsaved-item-error">
              {{ errorOf("table", item.tabId) }}
            </p>
          </article>
        </section>

        <section v-if="sqlFiles.length" class="unsaved-group">
          <h3>
            未保存 SQL 文件
            <span class="unsaved-group-count">{{ counts.sqlFiles }}</span>
          </h3>
          <article
            v-for="item in sqlFiles"
            :key="`file-${item.tabId}`"
            class="unsaved-item"
          >
            <div class="unsaved-item-main">
              <span class="unsaved-badge">未保存</span>
              <strong class="unsaved-item-title" :title="item.title">
                {{ item.title }}
              </strong>
              <span class="unsaved-item-meta">{{ item.connectionName }}</span>
              <span class="unsaved-item-path" :title="item.filePath">
                {{ item.filePath }}
              </span>
            </div>
            <div class="unsaved-item-actions">
              <button
                class="button ghost compact"
                :disabled="busy('sql-file', item.tabId)"
                @click="emit('focus', 'sql-file', item.tabId)"
              >
                跳转
              </button>
              <button
                class="button primary compact"
                :disabled="busy('sql-file', item.tabId)"
                @click="emit('save-file', item.tabId)"
              >
                {{ busy("sql-file", item.tabId) ? "保存中…" : "保存" }}
              </button>
            </div>
            <p v-if="errorOf('sql-file', item.tabId)" class="unsaved-item-error">
              {{ errorOf("sql-file", item.tabId) }}
            </p>
          </article>
        </section>

        <section v-if="running.length" class="unsaved-group">
          <h3>
            运行中查询
            <span class="unsaved-group-count">{{ counts.running }}</span>
          </h3>
          <article
            v-for="item in running"
            :key="`running-${item.tabId}`"
            class="unsaved-item"
          >
            <div class="unsaved-item-main">
              <span class="unsaved-badge accent">
                {{ item.stopping ? "停止中" : "执行中" }}
              </span>
              <strong class="unsaved-item-title" :title="item.title">
                {{ item.title }}
              </strong>
              <span class="unsaved-item-meta">
                {{ item.connectionName }}
                <template v-if="item.scope"> · {{ item.scope }}</template>
              </span>
              <span class="unsaved-item-meta">
                已运行 {{ durationLabel(item.startedAt) }}
              </span>
            </div>
            <div class="unsaved-item-actions">
              <button
                class="button ghost compact"
                :disabled="busy('running', item.tabId)"
                @click="emit('focus', 'running', item.tabId)"
              >
                跳转
              </button>
              <button
                class="button danger-ghost compact"
                :disabled="Boolean(stopDisabledReason(item))"
                :title="stopDisabledReason(item) || undefined"
                @click="emit('stop-query', item.tabId)"
              >
                {{ busy("running", item.tabId) ? "停止中…" : "停止" }}
              </button>
            </div>
            <p v-if="errorOf('running', item.tabId)" class="unsaved-item-error">
              {{ errorOf("running", item.tabId) }}
            </p>
          </article>
        </section>

        <p v-if="truncated" class="unsaved-work-note">
          仅显示前 200 条，请先处理部分工作后刷新。
        </p>
      </div>

      <div class="unsaved-work-footer">
        <span class="unsaved-work-total">共 {{ total }} 项</span>
        <div class="unsaved-work-footer-actions">
          <button class="button ghost compact" @click="emit('refresh')">
            <Icon name="refresh" :size="14" />
            刷新
          </button>
          <button class="button compact" @click="emit('close')">关闭</button>
        </div>
      </div>
    </div>
  </div>
</template>
