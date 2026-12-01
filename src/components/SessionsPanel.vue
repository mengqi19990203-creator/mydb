<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import ConfirmDialog from "./ConfirmDialog.vue";
import Icon from "./Icon.vue";
import * as api from "../lib/api";
import { writeClipboard } from "../lib/clipboard";
import type { Driver, ServerProcess } from "../lib/types";

const props = defineProps<{
  active: boolean;
  connectionId: string | null;
  driver: Driver | null;
  readOnly: boolean;
}>();

const emit = defineEmits<{
  status: [message: string];
  "open-server-activity": [];
}>();

const supported = computed(
  () => props.driver === "mysql" || props.driver === "postgres",
);
const processes = ref<ServerProcess[]>([]);
const loading = ref(false);
const error = ref("");
const autoRefresh = ref<0 | 5 | 10>(0);
const terminateTarget = ref<ServerProcess | null>(null);
const terminating = ref(false);
const terminateError = ref("");
const toast = ref("");
let requestId = 0;
let timer = 0;
let toastTimer = 0;

function flashToast(message: string) {
  toast.value = message;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = "";
  }, 1_800);
}

async function load(silent = false) {
  if (!props.active || !supported.value || !props.connectionId) return;
  const request = ++requestId;
  if (!silent) loading.value = true;
  error.value = "";
  try {
    const result = await api.serverProcesses(props.connectionId);
    if (request !== requestId) return;
    processes.value = result;
  } catch (reason) {
    if (request !== requestId) return;
    if (!silent) processes.value = [];
    error.value = String(reason);
  } finally {
    if (request === requestId) loading.value = false;
  }
}

function schedule() {
  window.clearInterval(timer);
  if (props.active && supported.value && autoRefresh.value) {
    timer = window.setInterval(() => {
      if (!loading.value) void load(true);
    }, autoRefresh.value * 1_000);
  }
}

function askTerminate(process: ServerProcess) {
  if (props.readOnly) return;
  terminateError.value = "";
  terminateTarget.value = process;
}

async function confirmTerminate() {
  const target = terminateTarget.value;
  terminateTarget.value = null;
  if (!target || !props.connectionId || terminating.value) return;
  terminating.value = true;
  terminateError.value = "";
  try {
    await api.terminateServerProcess(props.connectionId, target.id);
    flashToast(`已终止会话 ${target.id}`);
    emit("status", `已终止会话 ${target.id}`);
    await load(true);
  } catch (reason) {
    terminateError.value = String(reason);
    emit("status", String(reason));
  } finally {
    terminating.value = false;
  }
}

async function copyRows(rows: ServerProcess[]) {
  if (!rows.length) return;
  const text = [
    ["ID", "用户", "数据库", "状态", "时间（秒）", "SQL"].join("\t"),
    ...rows.map((row) =>
      [
        row.id,
        row.user,
        row.database,
        row.state,
        String(row.timeSeconds),
        (row.info ?? "").replace(/\s+/g, " ").trim(),
      ].join("\t"),
    ),
  ].join("\n");
  try {
    await writeClipboard(text);
    flashToast(`已复制 ${rows.length} 个会话`);
    emit("status", `已复制 ${rows.length} 个会话`);
  } catch (reason) {
    emit("status", String(reason));
  }
}

watch(
  () => [props.active, props.connectionId, props.driver] as const,
  ([active]) => {
    window.clearInterval(timer);
    if (!active) {
      requestId += 1;
      return;
    }
    processes.value = [];
    error.value = "";
    terminateError.value = "";
    if (supported.value) {
      void load();
      schedule();
    }
  },
  { immediate: true },
);

watch(autoRefresh, () => {
  if (props.active) schedule();
});

onBeforeUnmount(() => {
  window.clearInterval(timer);
  window.clearTimeout(toastTimer);
  requestId += 1;
});
</script>

<template>
  <div class="dock-panel sessions-panel">
    <div class="dock-panel-head">
      <span class="dock-panel-title">会话</span>
      <div class="panel-actions">
        <select
          v-if="supported"
          v-model.number="autoRefresh"
          class="sessions-refresh-select"
          title="自动刷新间隔"
          aria-label="自动刷新间隔"
        >
          <option :value="0">不自动刷新</option>
          <option :value="5">每 5 秒</option>
          <option :value="10">每 10 秒</option>
        </select>
        <button
          class="icon-button"
          title="刷新会话"
          aria-label="刷新会话"
          :disabled="!supported || loading"
          @click="load()"
        >
          <Icon name="refresh" :size="14" />
        </button>
        <button
          class="icon-button"
          title="显示全部会话"
          aria-label="复制全部会话"
          :disabled="!processes.length"
          @click="copyRows(processes)"
        >
          <Icon name="copy" :size="14" />
        </button>
      </div>
    </div>

    <div class="dock-panel-body">
      <div v-if="!supported" class="panel-empty">
        当前驱动不支持进程列表
      </div>
      <template v-else>
        <div class="sessions-toolbar">
          <button
            class="button ghost compact"
            @click="emit('open-server-activity')"
          >
            服务器活动…
          </button>
          <span v-if="readOnly" class="hint">
            只读连接不允许终止会话
          </span>
        </div>

        <div v-if="terminateError" class="dock-error" role="alert">
          <span>{{ terminateError }}</span>
        </div>
        <div v-if="loading" class="panel-empty">
          <span class="spinner"></span>
          正在读取会话…
        </div>
        <div v-else-if="error" class="dock-error" role="alert">
          <span>{{ error }}</span>
          <button class="button ghost compact" @click="load()">重试</button>
        </div>
        <div v-else-if="!processes.length" class="panel-empty">
          当前没有可见会话
        </div>
        <template v-else>
          <p v-if="processes.length >= 500" class="info-section-note">
            仅显示前 500 个会话。
          </p>
          <div class="sessions-table-wrap">
            <table class="sessions-table">
              <thead>
                <tr>
                  <th>ID</th>
                  <th>用户</th>
                  <th>数据库</th>
                  <th>状态</th>
                  <th>时间</th>
                  <th>SQL</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="process in processes" :key="process.id">
                  <td>{{ process.id }}</td>
                  <td :title="process.user">{{ process.user }}</td>
                  <td :title="process.database">{{ process.database }}</td>
                  <td :title="process.state">{{ process.state }}</td>
                  <td>{{ process.timeSeconds }}s</td>
                  <td class="sessions-sql" :title="process.info">
                    {{ process.info || "—" }}
                  </td>
                  <td class="sessions-actions">
                    <button
                      class="icon-button"
                      title="复制会话"
                      aria-label="复制会话"
                      @click="copyRows([process])"
                    >
                      <Icon name="copy" :size="13" />
                    </button>
                    <button
                      class="icon-button"
                      :title="
                        readOnly
                          ? '只读连接不允许终止会话'
                          : `终止会话 ${process.id}`
                      "
                      :aria-label="`终止会话 ${process.id}`"
                      :disabled="readOnly || terminating"
                      @click="askTerminate(process)"
                    >
                      <Icon name="close" :size="13" />
                    </button>
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </template>
      </template>
    </div>

    <ConfirmDialog
      :open="Boolean(terminateTarget)"
      title="终止会话"
      :message="`确定终止会话 ${terminateTarget?.id ?? ''}？`"
      :detail="
        terminateTarget
          ? `用户：${terminateTarget.user} · 数据库：${terminateTarget.database}\nSQL：${terminateTarget.info || '—'}`
          : null
      "
      confirm-text="终止"
      danger
      @confirm="confirmTerminate"
      @cancel="terminateTarget = null"
    />

    <div v-if="toast" class="dock-toast" role="status">{{ toast }}</div>
  </div>
</template>
