<script setup lang="ts">
/** A number field; `scale` shows a stored unit in a friendlier one, such as milliseconds in seconds. */
const props = withDefaults(defineProps<{ label: string; min: number; max: number; step?: number | 'any'; scale?: number; hint?: string }>(), { step: 1, scale: 1 })
const model = defineModel<number>({ required: true })

function update(event: Event) {
  const value = (event.target as HTMLInputElement).valueAsNumber
  if (Number.isFinite(value)) model.value = props.scale === 1 ? value : Math.round(value * props.scale)
}
</script>

<template>
  <label class="sys-field"><span>{{ label }}</span>
    <input type="number" class="admin-input" required :min="min" :max="max" :step="step" :value="model / scale" @input="update" />
    <small v-if="hint">{{ hint }}</small>
  </label>
</template>
