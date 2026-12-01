<script setup lang="ts">
import { displayInfoValue } from "../lib/info-format";
import type { InfoSection } from "../lib/types";

defineProps<{
  sections: InfoSection[];
}>();

const emit = defineEmits<{
  retry: [];
}>();
</script>

<template>
  <div class="info-sections">
    <section
      v-for="section in sections"
      :key="section.id"
      class="info-section"
      :aria-label="section.title"
    >
      <h3 class="info-section-title">{{ section.title }}</h3>
      <div v-if="section.error" class="info-section-error" role="alert">
        <span>{{ section.error }}</span>
        <button class="button ghost compact" @click="emit('retry')">重试</button>
      </div>
      <dl v-if="section.fields.length" class="info-field-list">
        <template v-for="(field, index) in section.fields" :key="`${section.id}-${index}-${field.label}`">
          <dt :title="field.hint">{{ field.label }}</dt>
          <dd
            :class="field.kind ? `info-value-${field.kind}` : undefined"
            :title="field.hint || field.value"
          >
            {{ displayInfoValue(field) }}
          </dd>
        </template>
      </dl>
      <p v-if="section.note" class="info-section-note">{{ section.note }}</p>
    </section>
  </div>
</template>
