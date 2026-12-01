<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Icon from "./Icon.vue";

const props = withDefaults(
  defineProps<{
    enabled: boolean;
    intervalSeconds: number;
    loading?: boolean;
    disabledReason?: string;
    failureCount?: number;
  }>(),
  {
    loading: false,
    disabledReason: "",
    failureCount: 0,
  },
);

const emit = defineEmits<{
  refresh: [];
  "select-interval": [seconds: number];
}>();

const INTERVAL_OPTIONS = [5, 10, 30, 60, 300] as const;

const menuOpen = ref(false);
const disabled = computed(() => Boolean(props.disabledReason));
const intervalLabel = computed(() => formatInterval(props.intervalSeconds));
const caretLabel = computed(() => {
  if (!props.enabled) return "自动";
  const failure =
    props.failureCount > 0 ? ` · 失败 ${props.failureCount} 次` : "";
  return `自动 ${intervalLabel.value}${failure}`;
});
const controlTitle = computed(() => {
  if (props.disabledReason) return props.disabledReason;
  if (props.enabled) {
    return `自动刷新：每 ${intervalLabel.value}（点击箭头修改或关闭）`;
  }
  return "自动刷新：当前关闭（点击箭头选择间隔）";
});
const refreshTitle = computed(() => {
  if (props.disabledReason) return props.disabledReason;
  if (props.loading) return "正在刷新…";
  return "立即刷新结果（静默刷新，不写入执行历史）";
});

function formatInterval(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  return `${Math.round(seconds / 60)}m`;
}

function toggleMenu() {
  if (disabled.value) return;
  menuOpen.value = !menuOpen.value;
}

function selectInterval(seconds: number) {
  menuOpen.value = false;
  emit("select-interval", seconds);
}

function refresh() {
  if (disabled.value || props.loading) return;
  emit("refresh");
}

function closeMenu() {
  menuOpen.value = false;
}

onMounted(() => window.addEventListener("click", closeMenu));
onBeforeUnmount(() => window.removeEventListener("click", closeMenu));
</script>

<template>
  <div
    class="auto-refresh-control"
    :class="{ 'is-active': enabled }"
    @click.stop
  >
    <button
      class="button ghost compact auto-refresh-refresh"
      :disabled="disabled || loading"
      :title="refreshTitle"
      aria-label="立即刷新结果"
      @click="refresh"
    >
      <Icon
        name="refresh"
        :size="13"
        :class="{ 'auto-refresh-spinner': loading }"
      />
    </button>
    <button
      class="button ghost compact auto-refresh-caret"
      :class="{ active: enabled }"
      :disabled="disabled"
      :title="controlTitle"
      :aria-label="controlTitle"
      :aria-expanded="menuOpen"
      @click="toggleMenu"
    >
      <span>{{ caretLabel }}</span>
      <Icon name="chevron-down" :size="11" />
    </button>
    <div v-if="menuOpen" class="context-menu auto-refresh-menu">
      <button class="context-menu-item" @click="selectInterval(0)">
        <span class="layout-check-slot">
          <Icon v-if="!enabled" name="check" :size="13" />
        </span>
        <span>关闭自动刷新</span>
      </button>
      <div class="context-separator"></div>
      <button
        v-for="seconds in INTERVAL_OPTIONS"
        :key="seconds"
        class="context-menu-item"
        @click="selectInterval(seconds)"
      >
        <span class="layout-check-slot">
          <Icon
            v-if="enabled && intervalSeconds === seconds"
            name="check"
            :size="13"
          />
        </span>
        <span>每 {{ formatInterval(seconds) }} 刷新</span>
      </button>
      <div class="context-separator"></div>
      <div class="auto-refresh-hint">仅只读查询 · 不写执行历史</div>
    </div>
  </div>
</template>

<style scoped>
.auto-refresh-control {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.auto-refresh-refresh {
  padding: 0 5px;
}

.auto-refresh-caret {
  gap: 3px;
  padding: 0 5px;
  color: var(--faint);
}

.auto-refresh-control.is-active .auto-refresh-caret {
  border-color: var(--accent);
  color: var(--accent);
}

.auto-refresh-menu {
  position: absolute;
  top: calc(100% + 5px);
  right: 0;
  z-index: var(--z-menu);
  min-width: 176px;
}

.auto-refresh-hint {
  padding: 4px 9px 2px;
  color: var(--faint);
  font-size: 10px;
  white-space: nowrap;
}

.auto-refresh-spinner {
  animation: auto-refresh-spin 1s linear infinite;
}

@keyframes auto-refresh-spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}
</style>
