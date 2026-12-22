<script setup lang="ts">
import { BookOpen } from '@lucide/vue'
import { RouterLink } from 'vue-router'

import SystemMcpSettings from '@/components/system/SystemMcpSettings.vue'
import SystemPageHeader from '@/components/system/SystemPageHeader.vue'
import { useI18n } from '@/composables/useI18n'

const { t } = useI18n()
</script>

<template>
  <section class="system-detail">
    <SystemPageHeader page="mcp" title="System MCP" :description="t('system.detail.mcpDescription')">
      <template #actions>
        <RouterLink to="/knowledge/settings" class="sys-button"><BookOpen class="size-3.5" aria-hidden="true" />Knowledge MCP</RouterLink>
      </template>
    </SystemPageHeader>
    <SystemMcpSettings />
  </section>
</template>
