import { readAdminWebToken } from '@/stores/auth'

import { apiUrl, jsonRequest, request, requestJson } from './client'

export type ResultDelivery = 'llm_then_tts' | 'direct_tts' | 'silent'

export interface SystemSettingsValues {
  conversation: {
    max_history_messages: number
    max_tool_result_chars: number
    max_calls_per_round: number
    max_rounds_per_turn: number
    tool_execution_budget_ms: number
    result_delivery: ResultDelivery
    tool_policy: { name: string; result_delivery: ResultDelivery }[]
  }
  speaker: {
    similarity_threshold: number
    min_clip_ms: number
    max_clip_ms: number
    min_speech_ms: number
  }
  device_enrollment: { enabled: boolean; transport: 'websocket' | 'ota'; code_ttl_seconds: number }
  device_push: {
    enabled: boolean
    endpoint: string
    broker_url: string
    broker_username: string
    client_username: string
    web_endpoint: string
    keepalive_seconds: number
    presence_interval_seconds: number
  }
  browser: { crawl: string; site_auth: string; news: string }
  history: { enabled: boolean; retention_days: number }
  features: {
    inference_api: boolean
    vision: boolean
    system_mcp: boolean
    memory: boolean
    wiki: boolean
    orchestrator: boolean
  }
}

export type SettingsSection = keyof SystemSettingsValues

export interface StoredPassword {
  set: boolean
  /** Set by an environment variable, which wins over a stored one. */
  from_environment: boolean
}

export interface SystemSettings {
  /** Differs in every server start. */
  boot_id: string
  revision: number
  settings: SystemSettingsValues
  broker_password: StoredPassword
  client_password: StoredPassword
  /** Saved sections the running server does not use yet. */
  restart_sections: SettingsSection[]
  /** Stored sections the server could not fully use at startup and that were not saved since. */
  rejected_sections: SettingsSection[]
}

/** An absent password keeps the stored one. */
export interface PushPasswords {
  broker_password?: string
  client_password?: string
}

const path = '/api/admin/system/settings'

export const systemSettingsApi = {
  get: (signal?: AbortSignal) => requestJson<SystemSettings>(path, {}, { signal }),
  save: <S extends SettingsSection>(
    section: S,
    values: SystemSettingsValues[S],
    revision: number,
    passwords: PushPasswords = {},
  ) => requestJson<SystemSettings>(`${path}/${section}`, jsonRequest('PUT', { values, ...passwords }), { revision }),
  restart: () => request('/api/admin/system/restart', { method: 'POST' }),
  /** The boot id of the server that answers now, if one does. Skips the API client: a restart is not an outage. */
  async bootId(): Promise<string | undefined> {
    try {
      const response = await fetch(apiUrl(path), { headers: { Authorization: `Bearer ${readAdminWebToken()}` }, cache: 'no-store' })
      return response.ok ? ((await response.json()) as SystemSettings).boot_id : undefined
    } catch {
      return undefined
    }
  },
}
