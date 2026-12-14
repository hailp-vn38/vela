import { computed, onBeforeUnmount, onMounted, reactive, ref } from 'vue'

import { formatApiError } from '@/api/errors'
import {
  systemMcpApi,
  type KnowledgeMcpAccess,
  type KnowledgeMcpCreatedToken,
  type KnowledgeMcpState,
  type KnowledgeMcpToken,
} from '@/api/systemMcp'
import { useI18n } from '@/composables/useI18n'
import { useErrorToast, useSuccessToast } from '@/composables/useNotify'

export type SnippetTab = 'mcp_json' | 'claude_cli' | 'headers' | 'curl'
export type ToolFilter = 'all' | 'read_only' | 'read_write'

function maskToken(token: string) {
  if (token.length <= 12) return '••••••••'
  return `${token.slice(0, 8)}••••••••${token.slice(-4)}`
}

/** State and actions for the Knowledge MCP settings, shared by its section components. */
export function useKnowledgeMcp() {
  const { locale } = useI18n()
  const isVi = computed(() => locale.value === 'vi')

  const state = ref<KnowledgeMcpState | null>(null)
  const loading = ref(true)
  const savingConfig = ref(false)
  const creatingToken = ref(false)
  const deletingTokenId = ref('')
  const error = ref('')
  useErrorToast(() => error.value, { retry: () => load() })
  const notice = ref('')
  useSuccessToast(() => notice.value, { onDismiss: () => (notice.value = '') })
  let loadAbortController: AbortController | null = null

  // Editable config form
  const formEnabled = ref(true)
  const formAllowWrite = ref(true)
  const formMaxConcurrency = ref(16)
  const formCallTimeoutMs = ref(30000)
  const formMaxResultChars = ref(12000)

  // Create token form
  const newTokenName = ref('')
  const newTokenAccess = ref<KnowledgeMcpAccess>('read_write')
  const newTokenCustom = ref('')
  const newlyCreatedToken = ref<KnowledgeMcpCreatedToken | null>(null)
  const sessionPlaintextTokens = ref<Record<string, string>>({})

  // UI helpers
  const selectedTokenId = ref('')
  const revealedTokens = ref<Record<string, boolean>>({})
  const copiedKey = ref('')
  const activeSnippetTab = ref<SnippetTab>('mcp_json')
  const toolFilter = ref<ToolFilter>('all')

  function syncFormFromState(data: KnowledgeMcpState) {
    formEnabled.value = data.enabled
    formAllowWrite.value = data.allow_write
    formMaxConcurrency.value = data.max_concurrency
    formCallTimeoutMs.value = data.call_timeout_ms
    formMaxResultChars.value = data.max_result_chars
    for (const tok of data.tokens) {
      if (tok.token) {
        sessionPlaintextTokens.value[tok.id] = tok.token
      }
    }
    if (!selectedTokenId.value || !data.tokens.some((tok) => tok.id === selectedTokenId.value)) {
      selectedTokenId.value = data.tokens[0]?.id ?? ''
    }
  }

  const resolvedBaseUrl = computed(() => {
    if (state.value?.base_url) return state.value.base_url
    const path = state.value?.path || '/mcp/knowledge'
    return `http://127.0.0.1:8000${path.startsWith('/') ? path : `/${path}`}`
  })

  function resolvePlaintextToken(tok: KnowledgeMcpToken): string | undefined {
    return sessionPlaintextTokens.value[tok.id] || tok.token
  }

  function displayTokenValue(tok: KnowledgeMcpToken): string {
    const plain = resolvePlaintextToken(tok)
    if (revealedTokens.value[tok.id] && plain) {
      return plain
    }
    return tok.masked_token || (plain ? maskToken(plain) : '••••••••')
  }

  const selectedTokenValue = computed(() => {
    const found = state.value?.tokens.find((tok) => tok.id === selectedTokenId.value)
    if (!found) return '<YOUR_MCP_TOKEN>'
    return resolvePlaintextToken(found) || '<YOUR_MCP_TOKEN>'
  })

  const snippetContent = computed(() => {
    const url = resolvedBaseUrl.value
    const token = selectedTokenValue.value
    if (activeSnippetTab.value === 'mcp_json') {
      return JSON.stringify(
        {
          mcpServers: {
            'voice-agent-knowledge': {
              type: 'streamable-http',
              url,
              headers: {
                Authorization: `Bearer ${token}`,
              },
            },
          },
        },
        null,
        2,
      )
    }
    if (activeSnippetTab.value === 'claude_cli') {
      return `claude mcp add --transport http voice-agent-knowledge "${url}" --header "Authorization: Bearer ${token}"`
    }
    if (activeSnippetTab.value === 'headers') {
      return `Endpoint URL: ${url}\nTransport: Streamable HTTP\nAuthorization: Bearer ${token}\nX-API-Key: ${token}`
    }
    return `curl -X POST "${url}" \\\n  -H "Authorization: Bearer ${token}" \\\n  -H "Content-Type: application/json" \\\n  -H "Accept: application/json, text/event-stream" \\\n  -H "MCP-Protocol-Version: 2025-11-25" \\\n  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'`
  })

  const filteredTools = computed(() => {
    const list = state.value?.tools ?? []
    if (toolFilter.value === 'all') return list
    return list.filter((tool) => tool.access === toolFilter.value)
  })

  const configDirty = computed(() => {
    if (!state.value) return false
    return (
      formEnabled.value !== state.value.enabled ||
      formAllowWrite.value !== state.value.allow_write ||
      Number(formMaxConcurrency.value) !== state.value.max_concurrency ||
      Number(formCallTimeoutMs.value) !== state.value.call_timeout_ms ||
      Number(formMaxResultChars.value) !== state.value.max_result_chars
    )
  })

  async function copyText(key: string, text: string) {
    try {
      await navigator.clipboard.writeText(text)
      copiedKey.value = key
      window.setTimeout(() => {
        if (copiedKey.value === key) copiedKey.value = ''
      }, 2000)
    } catch {
      error.value = isVi.value ? 'Không thể sao chép vào clipboard' : 'Clipboard unavailable'
    }
  }

  function toggleReveal(id: string) {
    revealedTokens.value[id] = !revealedTokens.value[id]
  }

  async function load() {
    loadAbortController?.abort()
    const controller = new AbortController()
    loadAbortController = controller
    loading.value = true
    error.value = ''
    try {
      const res = await systemMcpApi.knowledge(controller.signal)
      state.value = res
      syncFormFromState(res)
    } catch (cause) {
      if ((cause as { name?: string })?.name === 'AbortError') return
      error.value = formatApiError(cause)
    } finally {
      if (loadAbortController === controller) {
        loading.value = false
      }
    }
  }

  async function saveConfig() {
    savingConfig.value = true
    error.value = ''
    notice.value = ''
    try {
      const updated = await systemMcpApi.saveKnowledge(
        {
          enabled: formEnabled.value,
          allow_write: formAllowWrite.value,
          max_concurrency: Number(formMaxConcurrency.value),
          call_timeout_ms: Number(formCallTimeoutMs.value),
          max_result_chars: Number(formMaxResultChars.value),
        },
        state.value?.revision,
      )
      state.value = updated
      syncFormFromState(updated)
      notice.value = isVi.value
        ? 'Đã lưu cấu hình Knowledge MCP Server (áp dụng tức thì).'
        : 'Knowledge MCP configuration saved and applied immediately.'
    } catch (cause) {
      error.value = formatApiError(cause)
    } finally {
      savingConfig.value = false
    }
  }

  async function handleCreateToken() {
    const name = newTokenName.value.trim()
    if (!name) return
    creatingToken.value = true
    error.value = ''
    notice.value = ''
    try {
      const updated = await systemMcpApi.createToken({
        name,
        access: newTokenAccess.value,
        custom_token: newTokenCustom.value.trim() || undefined,
      })
      if (updated.created_token) {
        sessionPlaintextTokens.value[updated.created_token.id] = updated.created_token.token
        newlyCreatedToken.value = updated.created_token
        selectedTokenId.value = updated.created_token.id
        revealedTokens.value[updated.created_token.id] = true
      }
      state.value = updated
      syncFormFromState(updated)
      newTokenName.value = ''
      newTokenCustom.value = ''
      notice.value = isVi.value ? 'Đã tạo token MCP mới thành công.' : 'New MCP token created.'
    } catch (cause) {
      error.value = formatApiError(cause)
    } finally {
      creatingToken.value = false
    }
  }

  async function handleDeleteToken(tok: KnowledgeMcpToken) {
    deletingTokenId.value = tok.id
    error.value = ''
    notice.value = ''
    try {
      const updated = await systemMcpApi.deleteToken(tok.id)
      delete sessionPlaintextTokens.value[tok.id]
      state.value = updated
      if (newlyCreatedToken.value?.id === tok.id) {
        newlyCreatedToken.value = null
      }
      syncFormFromState(updated)
      notice.value = isVi.value
        ? `Đã thu hồi token "${tok.name}".`
        : `Revoked token "${tok.name}".`
    } catch (cause) {
      error.value = formatApiError(cause)
    } finally {
      deletingTokenId.value = ''
    }
  }

  onMounted(() => {
    void load()
  })

  onBeforeUnmount(() => {
    loadAbortController?.abort()
  })

  return reactive({
    isVi,
    state,
    loading,
    savingConfig,
    creatingToken,
    deletingTokenId,
    formEnabled,
    formAllowWrite,
    formMaxConcurrency,
    formCallTimeoutMs,
    formMaxResultChars,
    newTokenName,
    newTokenAccess,
    newTokenCustom,
    newlyCreatedToken,
    selectedTokenId,
    revealedTokens,
    copiedKey,
    activeSnippetTab,
    toolFilter,
    resolvedBaseUrl,
    snippetContent,
    filteredTools,
    configDirty,
    resolvePlaintextToken,
    displayTokenValue,
    copyText,
    toggleReveal,
    load,
    saveConfig,
    handleCreateToken,
    handleDeleteToken,
  })
}

export type KnowledgeMcp = ReturnType<typeof useKnowledgeMcp>
