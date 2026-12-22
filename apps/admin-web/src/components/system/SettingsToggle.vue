<script setup lang="ts">
defineProps<{ label: string; hint?: string }>()
const model = defineModel<boolean>({ required: true })
</script>

<template>
  <label class="assistant-enable">
    <div><span>{{ label }}</span><p v-if="hint">{{ hint }}</p></div>
    <input v-model="model" type="checkbox" class="sys-toggle-input" />
  </label>
</template>
