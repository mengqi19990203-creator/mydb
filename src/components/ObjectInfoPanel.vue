<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import Icon from "./Icon.vue";
import InfoSectionList from "./InfoSectionList.vue";
import * as api from "../lib/api";
import { writeClipboard } from "../lib/clipboard";
import { objectInfoToText } from "../lib/info-format";
import type { DockObject } from "../lib/right-dock";
import type { Driver, ObjectInfo } from "../lib/types";

const props = defineProps<{
  active: boolean;
  connectionId: string | null;
  driver: Driver | null;
  object: DockObject | null;
  readOnly: boolean;
  connectionStatus:
    | "idle"
    | "connecting"
    | "connected"
    | "failed"
    | "lost";
}>();

const emit = defineEmits<{
  status: [message: string];
  "open-structure": [object: DockObject];
  locate: [object: DockObject];
}>();

const info = ref<ObjectInfo | null>(null);
const loading = ref(false);
const error = ref("");
const toast = ref("");
let requestId = 0;
let toastTimer = 0;

const isSql = computed(
  () =>
    props.driver === "sqlite" ||
    props.driver === "mysql" ||
    props.driver === "postgres",
);

const kindLabels: Record<string, string> = {
  table: "表",
  view: "视图",
  matview: "物化视图",
  collection: "集合",
  timeseries: "时间序列集合",
  key: "键",
};

const objectKindLabel = computed(() =>
  props.object ? kindLabels[props.object.kind] ?? props.object.kind : "",
);

const objectKey = computed(() =>
  props.object
    ? `${props.object.connectionId}|${props.object.kind}|${props.object.scope}|${props.object.name}`
    : "",
);

function flashToast(message: string) {
  toast.value = message;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toast.value = "";
  }, 1_800);
}

async function load() {
  const object = props.object;
  if (!props.active || !props.connectionId || !object) return;
  const request = ++requestId;
  loading.value = true;
  error.value = "";
  try {
    const result = await api.objectInfo(
      props.connectionId,
      object.kind,
      object.name,
      object.scope || null,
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
    await writeClipboard(objectInfoToText(info.value));
    flashToast("已复制对象信息");
    emit("status", "已复制对象信息");
  } catch (reason) {
    emit("status", String(reason));
  }
}

watch(
  () => [props.active, objectKey.value] as const,
  ([active]) => {
    if (!active) return;
    if (!props.object) {
      info.value = null;
      error.value = "";
      loading.value = false;
      requestId += 1;
      return;
    }
    void load();
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  window.clearTimeout(toastTimer);
  requestId += 1;
});
</script>

<template>
  <div class="dock-panel object-info-panel">
    <div class="dock-panel-head">
      <span class="dock-panel-title">对象信息</span>
      <div class="panel-actions">
        <button
          class="icon-button"
          title="刷新对象信息"
          aria-label="刷新对象信息"
          :disabled="!object || loading"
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
      <div v-if="!object" class="panel-empty">
        打开一张表 / 选择一个集合 / 选择一个键后查看对象信息。
      </div>
      <template v-else>
        <dl class="dock-info-meta">
          <dt>对象</dt>
          <dd :title="object.name">{{ object.name }}</dd>
          <dt>类型</dt>
          <dd>{{ objectKindLabel }}</dd>
          <dt>范围</dt>
          <dd>{{ object.scope || "—" }}</dd>
          <dt v-if="info">生成时间</dt>
          <dd v-if="info">{{ info.generatedAt }}</dd>
        </dl>

        <div v-if="isSql" class="dock-object-actions">
          <button
            class="button ghost compact"
            :disabled="!object"
            @click="emit('open-structure', object)"
          >
            打开结构
          </button>
          <button
            class="button ghost compact"
            :disabled="!object"
            @click="emit('locate', object)"
          >
            在对象树中定位
          </button>
        </div>

        <div v-if="loading" class="panel-empty">
          <span class="spinner"></span>
          正在读取对象信息…
        </div>
        <div v-else-if="error" class="dock-error" role="alert">
          <span>{{ error }}</span>
          <button class="button ghost compact" @click="load">重试</button>
        </div>
        <InfoSectionList
          v-else-if="info"
          :sections="info.sections"
          @retry="load"
        />
      </template>
    </div>

    <div v-if="toast" class="dock-toast" role="status">{{ toast }}</div>
  </div>
</template>
