<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { RouterLink } from 'vue-router'

import { useI18n } from '@/composables/useI18n'
import { SYSTEM_PAGE_GROUPS, type SystemPage } from './system-pages'

const props = defineProps<{ current: SystemPage }>()
const { t } = useI18n()
const strip = ref<HTMLElement | null>(null)

// On a narrow screen the strip scrolls sideways; start with the current page in view.
onMounted(() => {
  const active = strip.value?.querySelector<HTMLElement>('[aria-current="page"]')
  if (strip.value && active) strip.value.scrollLeft = active.offsetLeft - (strip.value.clientWidth - active.offsetWidth) / 2
})
</script>

<template>
  <nav ref="strip" class="sys-nav" :aria-label="t('system.nav.label')">
    <div v-for="(group, index) in SYSTEM_PAGE_GROUPS" :key="index" class="sys-nav-group">
      <RouterLink v-for="page in group" :key="page" :to="page === 'overview' ? '/system' : `/system/${page}`"
        class="sys-nav-link" :aria-current="page === props.current ? 'page' : undefined">{{ t(`system.nav.${page}`) }}</RouterLink>
    </div>
  </nav>
</template>
