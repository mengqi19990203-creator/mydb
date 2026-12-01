<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import Icon from "./Icon.vue";
import InfoSectionList from "./InfoSectionList.vue";
import * as api from "../lib/api";
import { writeClipboard } from "../lib/clipboard";
import { serverInfoToText } from "../lib/info-format";
import type { Driver, ServerInfo } from "../lib/types";

const props = defineProps<{
  active: boolean;
  connectionId: string | null;
  connectionName: string;
  driver: Driver | null;
  scope: string;
  readOnly: boolean;
  connectionStatus:
    | "idle"
    | "connecting"
    | "connected"
    | "failed"
    | "lost";
}>();

const emit = defineEmits<{
  reconnect: [];
  status: [message: string];
}>();

const info = ref<ServerInfo | null>(null);
const loading = ref(false);
const error = ref("");
const toast = ref("");
let requestId = 0;
let toastTimer = 0;

function flashToast(message: string) {
  toast.value = message;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = "";
  }, 1_800);
}

function connectionWarning(): string {
  switch (props.connectionStatus) {
    case "connecting":
      return "正在建立连接…";
    case "failed":
      return "连接失败，信息页可能不可用。";
    case "lost":
      return "连接已断开，信息页可能不可用。";
    case "idle":
      return "连接尚未打开，打开连接后可读取服务器信息。";
    default:
      return "";
  }
}

async function load() {
  if (!props.active || !props.connectionId) return;
  const request = ++requestId;
  loading.value = true;
  error.value = "";
  try {
    const result = await api.serverInfo(
      props.connectionId,
      props.scope || null,
    );
    if (request !== requestId) return;
    info.value = result;
  } catch (reason) {
    if (request !== requestId) return;
    info.value = null;
    error.value = String(reason);
  } finally {
    if (request === requestId) loading.value = false;
  }
}

async function copyAll() {
  if (!info.value) return;
  try {
    await writeClipboard(serverInfoToText(info.value));
    flashToast("已复制服务器信息");
    emit("status", "已复制服务器信息");
  } catch (reason) {
    emit("status", String(reason));
  }
}

watch(
  () => [props.active, props.connectionId, props.scope] as const,
  ([active]) => {
    if (active) void load();
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  window.clearTimeout(toastTimer);
  requestId += 1;
});
</script>

<template>
  <div class="dock-panel info-panel">
    <div class="dock-panel-head">
      <span class="dock-panel-title">连接与服务器</span>
      <div class="panel-actions">
        <button
          class="icon-button"
          title="刷新信息"
          aria-label="刷新信息"
          :disabled="!connectionId || loading"
          @click="load"
        >
          <Icon name="refresh" :size="14" />
        </button>
        <button
          class="icon-button"
          title="复制全部"
          aria-label="复制全部"
          :disabled="!info"
          @click="copyAll"
        >
          <Icon name="copy" :size="14" />
        </button>
      </div>
    </div>

    <div class="dock-panel-body">
      <div v-if="!connectionId" class="panel-empty">
        请选择连接后查看服务器信息
      </div>
      <template v-else>
        <div
          v-if="
            connectionStatus !== 'connected' &&
            connectionWarning() &&
            (!info || error)
          "
          class="dock-banner"
          role="status"
        >
          <span>{{ connectionWarning() }}</span>
          <button
            v-if="connectionStatus !== 'connecting'"
            class="button ghost compact"
            @click="emit('reconnect')"
          >
            重试连接
          </button>
        </div>

        <div v-if="loading" class="panel-empty">
          <span class="spinner"></span>
          正在读取服务器信息…
        </div>
        <div v-else-if="error" class="dock-error" role="alert">
          <span>{{ error }}</span>
          <button class="button ghost compact" @click="load">重试</button>
        </div>
        <template v-else-if="info">
          <dl class="dock-info-meta">
            <dt>连接</dt>
            <dd>{{ info.connectionName }}</dd>
            <dt>驱动</dt>
            <dd>{{ info.driver }}</dd>
            <dt>目标</dt>
            <dd :title="info.target">{{ info.target }}</dd>
            <dt>范围</dt>
            <dd>{{ info.scope || "—" }}</dd>
            <dt>只读</dt>
            <dd>{{ info.readOnly ? "是" : "否" }}</dd>
            <dt>生成时间</dt>
            <dd>{{ info.generatedAt }}</dd>
          </dl>
          <InfoSectionList :sections="info.sections" @retry="load" />
        </template>
      </template>
    </div>

    <div v-if="toast" class="dock-toast" role="status">{{ toast }}</div>
  </div>
</template>
