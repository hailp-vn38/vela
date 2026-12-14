<script setup lang="ts">
import { ArrowLeft, BookOpen } from '@lucide/vue'
import { computed } from 'vue'
import { RouterLink } from 'vue-router'

import PageHeader from '@/components/admin/PageHeader.vue'
import SystemMcpSettings from '@/components/system/SystemMcpSettings.vue'
import { useI18n } from '@/composables/useI18n'

const { locale } = useI18n()
const isVi = computed(() => locale.value === 'vi')
</script>

<template>
  <section class="space-y-4">
    <PageHeader theme="mcp"
      :eyebrow="isVi ? 'HẠ TẦNG HỆ THỐNG' : 'SYSTEM INFRASTRUCTURE'"
      title="System MCP"
      :description="
        isVi
          ? 'Quyền dùng System tool của Studio Assistant. Knowledge MCP Server đã chuyển sang trang cài đặt wiki.'
          : 'Studio Assistant System tool grants. The Knowledge MCP Server now lives in the wiki settings.'
      "
    >
      <template #actions>
        <RouterLink
          to="/system"
          class="inline-flex h-9 items-center justify-center gap-2 rounded-md border border-input bg-background px-3 text-sm font-medium text-foreground transition-colors hover:bg-accent hover:text-accent-foreground"
        >
          <ArrowLeft class="size-4" />
          <span>{{ isVi ? 'Quay lại Hệ thống' : 'Back to System' }}</span>
        </RouterLink>
        <RouterLink
          to="/knowledge/settings"
          class="inline-flex h-9 items-center justify-center gap-2 rounded-md border border-input bg-background px-3 text-sm font-medium text-foreground transition-colors hover:bg-accent hover:text-accent-foreground"
        >
          <BookOpen class="size-4" />
          <span>Knowledge MCP</span>
        </RouterLink>
      </template>
    </PageHeader>

    <SystemMcpSettings />
  </section>
</template>
