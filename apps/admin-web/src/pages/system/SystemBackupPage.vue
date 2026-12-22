<script setup lang="ts">
import DatabaseBackupCard from '@/components/system/DatabaseBackupCard.vue'
import SystemPageHeader from '@/components/system/SystemPageHeader.vue'
import { useI18n } from '@/composables/useI18n'

const { t } = useI18n()
</script>

<template>
  <section class="system-detail backup-page" data-testid="system-backup-page">
    <SystemPageHeader page="backup" :title="t('system.hub.backupTitle')" :description="t('system.detail.backupDescription')" />
    <DatabaseBackupCard />
  </section>
</template>
