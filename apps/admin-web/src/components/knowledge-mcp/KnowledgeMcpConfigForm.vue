<script setup lang="ts">
import { Settings2, ShieldCheck } from '@lucide/vue'

import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'

import type { KnowledgeMcp } from './useKnowledgeMcp'

defineProps<{ mcp: KnowledgeMcp }>()

</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <Settings2 class="size-5 text-studio-cyan" />
        <span>{{ mcp.isVi ? 'Cấu hình MCP Server trên Web' : 'Web MCP Server Configuration' }}</span>
      </CardTitle>
      <CardDescription>
        {{
          mcp.isVi
            ? 'Điều chỉnh trạng thái bật/tắt, quyền ghi và giới hạn tài nguyên của Knowledge MCP Server ngay trên giao diện Web (có hiệu lực tức thì).'
            : 'Configure enabled mcp.state, write permissions, and execution limits directly from the web UI (applies immediately without restart).'
        }}
      </CardDescription>
    </CardHeader>
    <CardContent>
      <form class="space-y-4" @submit.prevent="mcp.saveConfig">
        <label class="flex items-start gap-3 rounded-lg border border-border p-3 cursor-pointer">
          <input
            v-model="mcp.formEnabled"
            type="checkbox"
            data-testid="mcp-enabled-checkbox"
            class="mt-1"
          />
          <div class="space-y-0.5 text-sm">
            <p class="font-medium">
              {{ mcp.isVi ? 'Bật Knowledge MCP Server (/mcp/knowledge)' : 'Enable Knowledge MCP Server (/mcp/knowledge)' }}
            </p>
            <p class="text-xs text-muted-foreground">
              {{
                mcp.isVi
                  ? 'Khi tắt, mọi yêu cầu tới /mcp/knowledge sẽ trả về 404 Not Found.'
                  : 'When disabled, requests to /mcp/knowledge return 404 Not Found.'
              }}
            </p>
          </div>
        </label>

        <label class="flex items-start gap-3 rounded-lg border border-border p-3 cursor-pointer">
          <input
            v-model="mcp.formAllowWrite"
            type="checkbox"
            data-testid="mcp-allow-write-checkbox"
            class="mt-1"
          />
          <div class="space-y-0.5 text-sm">
            <p class="font-medium">
              {{
                mcp.isVi
                  ? 'Cho phép công cụ Ghi / Ingest / Stage Sources (allow_write)'
                  : 'Allow Write, Ingest & Source Staging Tools (allow_write)'
              }}
            </p>
            <p class="text-xs text-muted-foreground">
              {{
                mcp.isVi
                  ? 'Khi tắt, tất cả các token (kể cả Read-Write) sẽ chỉ được phép gọi 7 công cụ tra cứu Read-Only.'
                  : 'When unchecked, all tokens are restricted to the 7 Read-Only query tools.'
              }}
            </p>
          </div>
        </label>

        <div class="grid gap-4 sm:grid-cols-3">
          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ mcp.isVi ? 'Max Concurrency' : 'Max Concurrency' }}</span>
            <input
              v-model.number="mcp.formMaxConcurrency"
              type="number"
              min="1"
              max="64"
              required
              class="admin-input w-full"
            />
          </label>

          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ mcp.isVi ? 'Timeout (ms)' : 'Call Timeout (ms)' }}</span>
            <input
              v-model.number="mcp.formCallTimeoutMs"
              type="number"
              min="1000"
              max="120000"
              step="1000"
              required
              class="admin-input w-full"
            />
          </label>

          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ mcp.isVi ? 'Max Result Chars' : 'Max Result Chars' }}</span>
            <input
              v-model.number="mcp.formMaxResultChars"
              type="number"
              min="512"
              max="64000"
              step="512"
              required
              class="admin-input w-full"
            />
          </label>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3 pt-2">
          <span class="text-xs text-muted-foreground">
            Revision: <code>{{ mcp.state?.revision ?? 1 }}</code>
          </span>
          <Button
            type="submit"
            :disabled="mcp.savingConfig || !mcp.configDirty"
            data-testid="save-mcp-config-btn"
          >
            <ShieldCheck class="size-4" />
            <span>{{ mcp.isVi ? 'Lưu cấu hình MCP' : 'Save MCP Configuration' }}</span>
          </Button>
        </div>
      </form>
    </CardContent>
  </Card>
</template>
