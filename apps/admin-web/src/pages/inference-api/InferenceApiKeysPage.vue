<script setup lang="ts">
import { Activity, AlertTriangle, KeyRound, MoreHorizontal, Pencil, Plus, Power, Search, Trash2 } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'

import { formatApiError, isApiError } from '@/api/errors'
import { inferenceApi } from '@/api/inference-api'
import type { InferenceApiKey } from '@/api/types/inference-api'
import BaseModal from '@/components/admin/BaseModal.vue'
import ConfirmDialog from '@/components/admin/ConfirmDialog.vue'
import DirectoryHero from '@/components/admin/DirectoryHero.vue'
import SecretRevealModal from '@/components/admin/SecretRevealModal.vue'
import { ActionMenu, MenuItem } from '@/components/ui/action-menu'
import { Button } from '@/components/ui/button'
import { useI18n } from '@/composables/useI18n'
import { notify, useErrorToast } from '@/composables/useNotify'

import InferenceApiTabs from './InferenceApiTabs.vue'
import {
  KEY_NAME_MAX_LENGTH,
  isValidKeyName,
  keyStatus,
  keyStatusBadgeClass,
  type InferenceKeyStatus,
} from './inferenceApiUi'

const router = useRouter()
const route = useRoute()
const { t, formatDateTime, formatRelative } = useI18n()

// Vue has no autofocus for elements inserted after mount.
const vFocus = { mounted: (el: HTMLElement) => el.focus() }

const keys = ref<InferenceApiKey[]>([])
const includeRevoked = ref(false)
const searchInput = ref('')
const search = ref('')
const highlightedId = ref<string | null>(null)
const loading = ref(true)
const errorMessage = ref('')
useErrorToast(() => errorMessage.value, { retry: () => load() })

let searchTimer: ReturnType<typeof setTimeout> | undefined
let highlightTimer: ReturnType<typeof setTimeout> | undefined

watch(searchInput, (value) => {
  clearTimeout(searchTimer)
  searchTimer = setTimeout(() => {
    search.value = value.trim().toLowerCase()
  }, 150)
})

const visibleKeys = computed(() =>
  keys.value.filter((key) => !search.value || key.name.toLowerCase().includes(search.value)),
)

const unrevokedKeys = computed(() => keys.value.filter((key) => key.revoked_at === null))

const heroStats = computed(() => {
  const cutoff = Date.now() / 1000 - 24 * 60 * 60
  return [
    {
      label: t('inferenceApi.keys.stat.active'),
      value: unrevokedKeys.value.filter((key) => key.enabled).length,
      icon: KeyRound,
      hint: t('inferenceApi.keys.stat.activeDesc'),
    },
    {
      label: t('inferenceApi.keys.stat.disabled'),
      value: unrevokedKeys.value.filter((key) => !key.enabled).length,
      icon: Power,
      hint: t('inferenceApi.keys.stat.disabledDesc'),
    },
    {
      label: t('inferenceApi.keys.stat.used24h'),
      value: unrevokedKeys.value.filter((key) => key.last_used_at !== null && key.last_used_at >= cutoff).length,
      icon: Activity,
      hint: t('inferenceApi.keys.stat.used24hDesc'),
    },
  ]
})

function toDate(seconds: number): Date {
  return new Date(seconds * 1000)
}

function statusLabel(status: InferenceKeyStatus): string {
  switch (status) {
    case 'active':
      return t('inferenceApi.keys.status.active')
    case 'disabled':
      return t('inferenceApi.keys.status.disabled')
    case 'revoked':
      return t('inferenceApi.keys.status.revoked')
  }
}

function replaceKey(next: InferenceApiKey) {
  keys.value = keys.value.map((key) => (key.id === next.id ? next : key))
}

function highlight(id: string) {
  highlightedId.value = id
  clearTimeout(highlightTimer)
  highlightTimer = setTimeout(() => {
    highlightedId.value = null
  }, 2000)
}

async function load() {
  loading.value = true
  errorMessage.value = ''
  try {
    const res = await inferenceApi.listKeys({ includeRevoked: includeRevoked.value })
    keys.value = res.keys
  } catch (cause) {
    errorMessage.value = formatApiError(cause)
  } finally {
    loading.value = false
  }
}

watch(includeRevoked, () => {
  void load()
})

// Create

const createOpen = ref(false)
const createName = ref('')
const creating = ref(false)
const createValid = computed(() => isValidKeyName(createName.value))

function openCreate() {
  createName.value = ''
  createOpen.value = true
}

// The secret lives here only while the reveal modal is open; closing clears it.
const revealed = ref<{ name: string; secret: string } | null>(null)
const revealTitle = computed(() =>
  revealed.value ? t('inferenceApi.reveal.title', { name: revealed.value.name }) : '',
)

async function submitCreate() {
  if (!createValid.value || creating.value) return
  creating.value = true
  try {
    const res = await inferenceApi.createKey({ name: createName.value.trim() })
    keys.value = [res.key, ...keys.value]
    highlight(res.key.id)
    createOpen.value = false
    revealed.value = { name: res.key.name, secret: res.secret }
    notify.success(t('inferenceApi.keys.create.success'))
  } catch (cause) {
    notify.error(formatApiError(cause))
  } finally {
    creating.value = false
  }
}

// Rename

const renameTarget = ref<InferenceApiKey | null>(null)
const renameName = ref('')
const renaming = ref(false)
const renameOpen = computed({
  get: () => renameTarget.value !== null,
  set: (open: boolean) => {
    if (!open) renameTarget.value = null
  },
})
const renameValid = computed(() => isValidKeyName(renameName.value))

function startRename(key: InferenceApiKey) {
  renameTarget.value = key
  renameName.value = key.name
}

async function submitRename() {
  const target = renameTarget.value
  if (!target || !renameValid.value || renaming.value) return
  renaming.value = true
  try {
    const res = await inferenceApi.updateKey(target.id, { name: renameName.value.trim() }, target.revision)
    replaceKey(res.key)
    renameTarget.value = null
    notify.success(t('inferenceApi.keys.rename.success'))
  } catch (cause) {
    if (isApiError(cause) && cause.status === 409) {
      renameTarget.value = null
      notify.error(t('inferenceApi.keys.conflict'))
      void load()
    } else {
      notify.error(formatApiError(cause))
    }
  } finally {
    renaming.value = false
  }
}

// Enable / disable: optimistic, rolled back on error.

async function toggleEnabled(key: InferenceApiKey) {
  const next = !key.enabled
  replaceKey({ ...key, enabled: next })
  try {
    const res = await inferenceApi.updateKey(key.id, { enabled: next }, key.revision)
    replaceKey(res.key)
    if (next) {
      notify.success(t('inferenceApi.keys.toggle.on'))
    } else {
      notify.success(t('inferenceApi.keys.toggle.off'))
      notify.info(t('inferenceApi.keys.toggle.offHint'))
    }
  } catch (cause) {
    replaceKey(key)
    notify.error(formatApiError(cause))
  }
}

// Revoke

const revokeTarget = ref<InferenceApiKey | null>(null)
const revokeOpen = computed({
  get: () => revokeTarget.value !== null,
  set: (open: boolean) => {
    if (!open) revokeTarget.value = null
  },
})
const revokeTitle = computed(() =>
  revokeTarget.value ? t('inferenceApi.keys.revoke.title', { name: revokeTarget.value.name }) : '',
)
const revokeDescription = computed(() =>
  revokeTarget.value ? t('inferenceApi.keys.revoke.desc', { prefix: revokeTarget.value.key_prefix }) : '',
)

async function confirmRevoke() {
  // ConfirmDialog clears revokeTarget right after emitting, so read the target before awaiting.
  const target = revokeTarget.value
  if (!target) return
  try {
    await inferenceApi.revokeKey(target.id)
    if (includeRevoked.value) {
      replaceKey({ ...target, revoked_at: Math.floor(Date.now() / 1000) })
    } else {
      keys.value = keys.value.filter((key) => key.id !== target.id)
    }
    notify.success(t('inferenceApi.keys.revoke.success'))
  } catch (cause) {
    notify.error(formatApiError(cause))
  }
}

function viewUsage(key: InferenceApiKey) {
  void router.push({ name: 'inference-api-usage', query: { key_id: key.id } })
}

onMounted(() => {
  if (route.query.create === '1') {
    openCreate()
    const query = { ...route.query }
    delete query.create
    void router.replace({ query })
  }
  void load()
})

onBeforeUnmount(() => {
  clearTimeout(searchTimer)
  clearTimeout(highlightTimer)
  revealed.value = null
})
</script>

<template>
  <section class="space-y-4" data-testid="inference-api-keys-page">
    <DirectoryHero
      tone="inference"
      :eyebrow="t('inferenceApi.eyebrow')"
      :title="t('inferenceApi.tabs.keys')"
      :intro="t('inferenceApi.intro')"
      :stats="heroStats"
    />

    <InferenceApiTabs />

    <div
      v-if="errorMessage"
      data-testid="inference-api-keys-error"
      role="alert"
      class="studio-panel flex flex-wrap items-center justify-between gap-3 p-4"
    >
      <div class="flex items-start gap-2.5">
        <AlertTriangle class="mt-0.5 size-4 shrink-0 text-danger" aria-hidden="true" />
        <div>
          <p class="text-sm font-bold text-foreground">{{ t('inferenceApi.error.title') }}</p>
          <p class="text-xs text-muted-foreground">{{ errorMessage }}</p>
        </div>
      </div>
      <Button variant="outline" size="sm" @click="load">{{ t('inferenceApi.error.retry') }}</Button>
    </div>

    <div v-else class="studio-panel overflow-hidden">
      <div class="flex flex-wrap items-center gap-2.5 border-b border-border/70 p-4">
        <div class="relative min-w-[220px] flex-1">
          <Search class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" aria-hidden="true" />
          <input
            v-model="searchInput"
            data-input="key-search"
            type="search"
            class="admin-input pl-9 text-xs"
            :placeholder="t('inferenceApi.keys.search')"
            :aria-label="t('inferenceApi.keys.search')"
          />
        </div>
        <label class="flex cursor-pointer items-center gap-2 text-xs text-muted-foreground">
          <input v-model="includeRevoked" type="checkbox" data-toggle="include-revoked" class="size-3.5 accent-[var(--studio-violet)]" />
          {{ t('inferenceApi.keys.showRevoked') }}
        </label>
        <Button size="sm" class="h-8 gap-1.5 text-xs" data-action="create-key" @click="openCreate">
          <Plus class="size-3.5" aria-hidden="true" />{{ t('inferenceApi.action.createKey') }}
        </Button>
      </div>

      <div
        v-if="loading"
        data-keys-skeleton
        role="status"
        aria-busy="true"
        :aria-label="t('common.loading')"
        class="card-shimmer m-4 h-48 rounded-xl"
      />

      <div v-else-if="keys.length === 0" data-testid="keys-empty" class="flex flex-col items-center gap-3 px-6 py-10 text-center">
        <span class="flex size-12 items-center justify-center rounded-full bg-muted text-muted-foreground">
          <KeyRound class="size-5" aria-hidden="true" />
        </span>
        <div>
          <p class="text-sm font-bold text-foreground">{{ t('inferenceApi.keys.empty.title') }}</p>
          <p class="mt-1 text-xs text-muted-foreground">{{ t('inferenceApi.keys.empty.desc') }}</p>
        </div>
        <Button size="sm" data-action="create-key-empty" @click="openCreate">{{ t('inferenceApi.action.createKey') }}</Button>
      </div>

      <div v-else-if="visibleKeys.length === 0" data-testid="keys-no-match" class="px-6 py-8 text-center text-xs text-muted-foreground">
        {{ t('inferenceApi.keys.noMatch', { q: searchInput.trim() }) }}
      </div>

      <div v-else>
        <div class="hidden border-b border-border/60 bg-surface/30 px-4 py-2.5 text-[11px] font-semibold uppercase text-muted-foreground md:grid md:grid-cols-[minmax(0,1.3fr)_minmax(0,1fr)_auto_minmax(0,1fr)_auto_auto] md:gap-3">
          <span>{{ t('inferenceApi.keys.colName') }}</span>
          <span>{{ t('inferenceApi.keys.colKey') }}</span>
          <span>{{ t('inferenceApi.keys.colStatus') }}</span>
          <span>{{ t('inferenceApi.keys.colLastUsed') }}</span>
          <span>{{ t('inferenceApi.keys.colCreated') }}</span>
          <span class="sr-only">{{ t('inferenceApi.keys.colActions') }}</span>
        </div>

        <ul class="divide-y divide-border/60" data-testid="keys-list">
          <li
            v-for="key in visibleKeys"
            :key="key.id"
            :data-key-row="key.id"
            :data-status="keyStatus(key)"
            class="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-3 gap-y-1.5 px-4 py-3 text-xs transition-colors md:grid-cols-[minmax(0,1.3fr)_minmax(0,1fr)_auto_minmax(0,1fr)_auto_auto] md:gap-3"
            :class="highlightedId === key.id ? 'bg-success/10' : undefined"
          >
            <span
              class="col-start-1 row-start-1 min-w-0 truncate text-sm font-bold text-foreground md:col-auto md:row-auto"
              :class="keyStatus(key) === 'revoked' ? 'text-muted-foreground line-through' : undefined"
            >
              {{ key.name }}
            </span>
            <code class="col-start-1 row-start-2 min-w-0 truncate font-mono text-[11px] text-muted-foreground md:col-auto md:row-auto">{{ key.key_prefix }}…</code>
            <span
              data-status-badge
              class="col-start-2 row-start-1 inline-flex w-fit items-center justify-self-end rounded-full border px-2 py-0.5 text-[11px] font-medium md:col-auto md:row-auto md:justify-self-auto"
              :class="keyStatusBadgeClass(keyStatus(key))"
            >
              {{ statusLabel(keyStatus(key)) }}
            </span>
            <span
              class="col-span-2 col-start-2 row-start-2 justify-self-end text-[11px] text-muted-foreground md:col-auto md:row-auto md:justify-self-auto"
              :title="key.last_used_at === null ? undefined : formatDateTime(toDate(key.last_used_at))"
            >
              {{ key.last_used_at === null ? t('inferenceApi.keys.neverUsed') : formatRelative(toDate(key.last_used_at).toISOString()) }}
            </span>
            <span class="hidden text-[11px] text-muted-foreground md:block">{{ formatDateTime(toDate(key.created_at)) }}</span>

            <ActionMenu
              :label="t('inferenceApi.keys.menu.label')"
              :data-key-actions="key.id"
              class="col-start-3 row-start-1 justify-self-end md:col-auto md:row-auto"
            >
              <template #trigger>
                <MoreHorizontal class="size-4" aria-hidden="true" />
              </template>
              <template v-if="keyStatus(key) === 'revoked'">
                <MenuItem data-action="view-usage" @select="viewUsage(key)">
                  <Activity class="size-3.5" aria-hidden="true" />{{ t('inferenceApi.keys.menu.viewUsage') }}
                </MenuItem>
              </template>
              <template v-else>
                <MenuItem data-action="rename" @select="startRename(key)">
                  <Pencil class="size-3.5" aria-hidden="true" />{{ t('inferenceApi.keys.menu.rename') }}
                </MenuItem>
                <MenuItem data-action="toggle" @select="toggleEnabled(key)">
                  <Power class="size-3.5" aria-hidden="true" />{{ key.enabled ? t('inferenceApi.keys.menu.disable') : t('inferenceApi.keys.menu.enable') }}
                </MenuItem>
                <div role="separator" class="my-1 h-px bg-border" />
                <MenuItem variant="danger" data-action="revoke" @select="revokeTarget = key">
                  <Trash2 class="size-3.5" aria-hidden="true" />{{ t('inferenceApi.keys.menu.revoke') }}
                </MenuItem>
              </template>
            </ActionMenu>
          </li>
        </ul>
      </div>
    </div>

    <BaseModal
      v-model="createOpen"
      :title="t('inferenceApi.keys.create.title')"
      :description="t('inferenceApi.keys.nameHint')"
      width-class="max-w-md"
      data-testid="create-key-modal"
    >
      <form id="create-key-form" class="space-y-1.5" @submit.prevent="submitCreate">
        <label class="block space-y-1.5">
          <span class="text-xs font-semibold text-muted-foreground">{{ t('inferenceApi.keys.create.nameLabel') }}</span>
          <input
            v-model="createName"
            v-focus
            data-input="key-name"
            class="admin-input text-sm"
            :placeholder="t('inferenceApi.keys.create.placeholder')"
            :aria-invalid="createName !== '' && !createValid"
          />
        </label>
        <p data-name-counter class="text-right font-mono text-[11px]" :class="createValid || createName === '' ? 'text-muted-foreground' : 'text-danger'">
          {{ createName.length }}/{{ KEY_NAME_MAX_LENGTH }}
        </p>
      </form>
      <template #footer>
        <div class="flex justify-end gap-2">
          <Button variant="outline" @click="createOpen = false">{{ t('common.cancel') }}</Button>
          <Button type="submit" form="create-key-form" data-action="submit-create" :disabled="!createValid || creating">
            {{ t('inferenceApi.keys.create.submit') }}
          </Button>
        </div>
      </template>
    </BaseModal>

    <BaseModal
      v-model="renameOpen"
      :title="t('inferenceApi.keys.rename.title')"
      :description="t('inferenceApi.keys.nameHint')"
      width-class="max-w-md"
      data-testid="rename-key-modal"
    >
      <form id="rename-key-form" class="space-y-1.5" @submit.prevent="submitRename">
        <input
          v-model="renameName"
          v-focus
          data-input="rename-key"
          class="admin-input text-sm"
          :aria-invalid="renameName !== '' && !renameValid"
        />
        <p class="text-right font-mono text-[11px]" :class="renameValid || renameName === '' ? 'text-muted-foreground' : 'text-danger'">
          {{ renameName.length }}/{{ KEY_NAME_MAX_LENGTH }}
        </p>
      </form>
      <template #footer>
        <div class="flex justify-end gap-2">
          <Button variant="outline" @click="renameTarget = null">{{ t('common.cancel') }}</Button>
          <Button type="submit" form="rename-key-form" data-action="submit-rename" :disabled="!renameValid || renaming">
            {{ t('inferenceApi.keys.rename.submit') }}
          </Button>
        </div>
      </template>
    </BaseModal>

    <ConfirmDialog
      v-model="revokeOpen"
      :title="revokeTitle"
      :description="revokeDescription"
      :confirm-label="t('inferenceApi.keys.revoke.confirm')"
      tone="danger"
      @confirm="confirmRevoke"
    />

    <SecretRevealModal
      :open="revealed !== null"
      :title="revealTitle"
      :secret="revealed?.secret ?? ''"
      @close="revealed = null"
    />
  </section>
</template>
