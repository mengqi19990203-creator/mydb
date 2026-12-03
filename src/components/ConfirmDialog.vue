<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";

const props = defineProps<{
  open: boolean;
  title: string;
  message: string;
  detail?: string | null;
  confirmText?: string;
  cancelText?: string;
  extraText?: string;
  danger?: boolean;
  /** When set, the user must type this text exactly before confirming. */
  requiredText?: string;
}>();

const emit = defineEmits<{
  confirm: [];
  cancel: [];
  extra: [];
}>();

function confirm() {
  if (canConfirm.value) emit("confirm");
}

const modalRef = ref<HTMLElement | null>(null);
const cancelRef = ref<HTMLButtonElement | null>(null);
const typedInputRef = ref<HTMLInputElement | null>(null);
const typed = ref("");
const canConfirm = computed(
  () =>
    !props.requiredText ||
    typed.value.trim() === (props.requiredText ?? "").trim(),
);

function focusables(): HTMLElement[] {
  const modal = modalRef.value;
  if (!modal) return [];
  return Array.from(
    modal.querySelectorAll<HTMLElement>(
      'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
    ),
  );
}

function onKeydown(event: KeyboardEvent) {
  if (!props.open) return;
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    emit("cancel");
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
      typed.value = "";
      document.addEventListener("keydown", onKeydown, true);
      await nextTick();
      (typedInputRef.value ?? cancelRef.value)?.focus();
    } else {
      document.removeEventListener("keydown", onKeydown, true);
    }
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  document.removeEventListener("keydown", onKeydown, true);
});
</script>

<template>
  <div v-if="open" class="modal-backdrop" @click.self="emit('cancel')">
    <div
      ref="modalRef"
      class="modal confirm-modal"
      role="dialog"
      aria-modal="true"
      :aria-label="title"
    >
      <h2>{{ title }}</h2>
      <p class="confirm-message">{{ message }}</p>
      <pre v-if="detail" class="confirm-detail">{{ detail }}</pre>
      <label v-if="requiredText" class="confirm-typed">
        <span>
          请输入 <code>{{ requiredText }}</code> 以确认：
        </span>
        <input
          ref="typedInputRef"
          v-model="typed"
          autocomplete="off"
          spellcheck="false"
          :placeholder="requiredText"
          @keydown.enter.prevent="confirm"
        />
      </label>
      <div class="confirm-actions">
        <button
          ref="cancelRef"
          class="button ghost"
          @click="emit('cancel')"
        >
          {{ cancelText ?? "取消" }}
        </button>
        <button
          v-if="extraText"
          class="button ghost"
          @click="emit('extra')"
        >
          {{ extraText }}
        </button>
        <button
          class="button"
          :class="danger === false ? 'primary' : 'danger'"
          :disabled="!canConfirm"
          @click="confirm"
        >
          {{ confirmText ?? "确认" }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.confirm-typed {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 0 20px 12px;
  color: var(--muted);
  font-size: 12px;
}

.confirm-typed code {
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--surface-well);
  color: var(--danger);
  font-family: var(--font-mono);
}
</style>