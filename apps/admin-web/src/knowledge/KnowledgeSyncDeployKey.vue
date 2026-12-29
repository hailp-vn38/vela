<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import type { SyncBackend, SyncDeployKey } from './sync'
import { githubDeployKeyUrl, syncErrorMessage } from './sync'
import { useI18n } from './integration'

type DeployKeyBackend = Required<Pick<SyncBackend, 'deployKey' | 'createDeployKey' | 'testRemote'>>
const props = defineProps<{ backend: DeployKeyBackend; remoteUrl: string; branch: string }>()
const { t } = useI18n()
const key = ref<SyncDeployKey | null>(null)
const busy = ref(false)
const copied = ref(false)
const result = ref('')
const failure = ref('')
const locale = computed(() => document.documentElement.lang === 'vi' ? 'vi' : 'en')
const addKeyUrl = computed(() => githubDeployKeyUrl(props.remoteUrl))

async function run(work: () => Promise<void>) {
  busy.value = true
  failure.value = ''
  result.value = ''
  try { await work() } catch (cause) {
    const code = String((cause as { code?: unknown })?.code ?? '')
    failure.value = code === 'sync_auth' ? t('knowledgeSync.deployKey.authFailed') : syncErrorMessage(cause, locale.value)
  } finally { busy.value = false }
}

function create() {
  const rotate = key.value !== null
  if (rotate && !window.confirm(t('knowledgeSync.deployKey.rotateConfirm'))) return
  void run(async () => { key.value = await props.backend.createDeployKey(rotate) })
}

async function copy() {
  if (!key.value) return
  await navigator.clipboard.writeText(key.value.public_key)
  copied.value = true
  setTimeout(() => { copied.value = false }, 2000)
}

function test() {
  void run(async () => {
    const { branch_exists } = await props.backend.testRemote(props.remoteUrl, props.branch)
    result.value = t(branch_exists ? 'knowledgeSync.deployKey.testOk' : 'knowledgeSync.deployKey.testOkEmpty', { branch: props.branch })
  })
}

onMounted(() => run(async () => { key.value = await props.backend.deployKey() }))
</script>

<template>
  <fieldset class="knowledge-sync-key" data-testid="sync-deploy-key">
    <legend>{{ t('knowledgeSync.deployKey.title') }}</legend>
    <template v-if="key">
      <textarea :value="key.public_key" readonly rows="3" aria-label="SSH public key" @focus="($event.target as HTMLTextAreaElement).select()" />
      <small>{{ t('knowledgeSync.deployKey.fingerprint', { fingerprint: key.fingerprint }) }}</small>
      <p>{{ t('knowledgeSync.deployKey.hint') }}</p>
    </template>
    <p v-else>{{ t('knowledgeSync.deployKey.none') }}</p>
    <div class="knowledge-sync-key__actions">
      <button v-if="key" type="button" @click="copy">
        {{ copied ? t('knowledgeSync.deployKey.copied') : t('knowledgeSync.deployKey.copy') }}
      </button>
      <a v-if="key && addKeyUrl" :href="addKeyUrl" target="_blank" rel="noopener noreferrer">{{ t('knowledgeSync.deployKey.addOnGitHub') }}</a>
      <button v-if="key" type="button" :disabled="busy || !remoteUrl || !branch" @click="test">{{ t('knowledgeSync.deployKey.test') }}</button>
      <button type="button" :disabled="busy" @click="create">
        {{ key ? t('knowledgeSync.deployKey.rotate') : t('knowledgeSync.deployKey.create') }}
      </button>
    </div>
    <p v-if="result" role="status" class="knowledge-sync-key__ok">{{ result }}</p>
    <p v-if="failure" role="alert" class="knowledge-sync-key__error">{{ failure }}</p>
  </fieldset>
</template>

<style scoped>
.knowledge-sync-key { display: grid; gap: .5rem; margin: 0; padding: .75rem; border: 1px solid color-mix(in srgb, currentColor 20%, transparent); border-radius: .35rem; }
.knowledge-sync-key legend { padding: 0 .3rem; font-weight: 600; }
.knowledge-sync-key textarea { width: 100%; font-family: ui-monospace, monospace; font-size: .8rem; resize: none; overflow-wrap: anywhere; }
.knowledge-sync-key p { margin: 0; font-size: .85rem; }
.knowledge-sync-key__actions { display: flex; flex-wrap: wrap; align-items: center; gap: .6rem; }
.knowledge-sync-key__ok { color: #067647; }
.knowledge-sync-key__error { color: #b42318; }
</style>
