<script setup lang="ts">
import { Check, Copy, KeyRound, Link2, Server, Terminal, Wrench } from '@lucide/vue'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'

import type { KnowledgeMcp } from './useKnowledgeMcp'

defineProps<{ mcp: KnowledgeMcp }>()

</script>

<template>
  <div class="space-y-4">
    <!-- Summary Strip -->
    <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 xl:grid-cols-4">
      <Card>
        <CardContent class="flex items-center justify-between pt-6">
          <div class="space-y-1">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ mcp.isVi ? 'Trạng thái MCP' : 'MCP Status' }}
            </p>
            <div class="flex items-center gap-2">
              <Badge :variant="mcp.state?.enabled ? 'success' : 'secondary'" data-testid="mcp-status-badge">
                {{ mcp.state?.enabled ? (mcp.isVi ? 'Đang bật (Online)' : 'Enabled') : mcp.isVi ? 'Đang tắt' : 'Disabled' }}
              </Badge>
              <Badge variant="outline">
                {{ mcp.state?.allow_write ? 'Read-Write' : 'Read-Only' }}
              </Badge>
            </div>
          </div>
          <Server class="size-6 text-studio-violet" />
        </CardContent>
      </Card>

      <Card>
        <CardContent class="flex items-center justify-between pt-6">
          <div class="min-w-0 flex-1 space-y-1 pr-2">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ mcp.isVi ? 'Endpoint Path' : 'Endpoint Path' }}
            </p>
            <p class="truncate font-mono text-sm font-semibold">
              {{ mcp.state?.path ?? '/mcp/knowledge' }}
            </p>
          </div>
          <Link2 class="size-6 shrink-0 text-studio-cyan" />
        </CardContent>
      </Card>

      <Card>
        <CardContent class="flex items-center justify-between pt-6">
          <div class="space-y-1">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ mcp.isVi ? 'Token đang hoạt động' : 'Active Tokens' }}
            </p>
            <p class="text-2xl font-bold">{{ mcp.state?.tokens.length ?? 0 }}</p>
          </div>
          <KeyRound class="size-6 text-amber-500" />
        </CardContent>
      </Card>

      <Card>
        <CardContent class="flex items-center justify-between pt-6">
          <div class="space-y-1">
            <p class="text-xs font-medium uppercase tracking-wider text-muted-foreground">
              {{ mcp.isVi ? 'Công cụ MCP (Read / Full)' : 'MCP Tools (Read / Full)' }}
            </p>
            <p class="text-2xl font-bold">
              {{ mcp.state?.read_only_tools_count ?? 7 }} / {{ mcp.state?.read_write_tools_count ?? 16 }}
            </p>
          </div>
          <Wrench class="size-6 text-emerald-500" />
        </CardContent>
      </Card>
    </div>

    <!-- Base URL & Client Config Generator -->
    <Card>
      <CardHeader>
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <CardTitle class="flex items-center gap-2">
              <Terminal class="size-5 text-studio-violet" />
              <span>{{ mcp.isVi ? 'Base URL & Cấu hình kết nối Client Agent' : 'Base URL & Client Agent Connection Config' }}</span>
            </CardTitle>
            <CardDescription class="mt-1">
              {{
                mcp.isVi
                  ? 'Sao chép trực tiếp Base URL hoặc đoạn mã cấu hình chuẩn Streamable HTTP MCP cho Claude Code, Cursor, Claude Desktop hoặc Agent tùy chỉnh.'
                  : 'Copy the Streamable HTTP MCP Base URL or ready-to-use configuration snippets for Claude Code, Cursor, Claude Desktop, or custom Agents.'
              }}
            </CardDescription>
          </div>
        </div>
      </CardHeader>
      <CardContent class="space-y-4">
        <div class="grid gap-4 lg:grid-cols-3">
          <div class="space-y-1.5 lg:col-span-2">
            <label class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              {{ mcp.isVi ? 'MCP Base URL (Streamable HTTP)' : 'MCP Base URL (Streamable HTTP)' }}
            </label>
            <div class="flex items-center gap-2">
              <input
                :value="mcp.resolvedBaseUrl"
                readonly
                data-testid="mcp-base-url-input"
                class="admin-input flex-1 font-mono text-sm"
              />
              <Button
                type="button"
                variant="outline"
                data-testid="copy-base-url-btn"
                @click="mcp.copyText('base_url', mcp.resolvedBaseUrl)"
              >
                <Check v-if="mcp.copiedKey === 'base_url'" class="size-4 text-emerald-500" />
                <Copy v-else class="size-4" />
                <span>{{ mcp.copiedKey === 'base_url' ? (mcp.isVi ? 'Đã chép' : 'Copied') : mcp.isVi ? 'Copy URL' : 'Copy URL' }}</span>
              </Button>
            </div>
          </div>

          <div class="space-y-1.5">
            <label class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              {{ mcp.isVi ? 'Chọn Token điền vào Config' : 'Token for Config Snippet' }}
            </label>
            <select v-model="mcp.selectedTokenId" class="admin-input w-full text-sm">
              <option v-if="!mcp.state?.tokens.length" value="">
                {{ mcp.isVi ? '— Chưa có token (Hãy tạo bên dưới) —' : '— No token yet (Create one below) —' }}
              </option>
              <option v-for="tok in mcp.state?.tokens ?? []" :key="tok.id" :value="tok.id">
                {{ tok.name }} ({{ tok.access === 'read_write' ? 'Read-Write' : 'Read-Only' }})
              </option>
            </select>
          </div>
        </div>

        <!-- Snippet Tabs -->
        <div class="space-y-2">
          <div class="flex flex-wrap items-center justify-between gap-2 border-b border-border pb-2">
            <div class="flex flex-wrap gap-1.5">
              <Button
                type="button"
                size="sm"
                :variant="mcp.activeSnippetTab === 'mcp_json' ? 'default' : 'ghost'"
                @click="mcp.activeSnippetTab = 'mcp_json'"
              >
                MCP JSON (Cursor / Claude)
              </Button>
              <Button
                type="button"
                size="sm"
                :variant="mcp.activeSnippetTab === 'claude_cli' ? 'default' : 'ghost'"
                @click="mcp.activeSnippetTab = 'claude_cli'"
              >
                Claude Code CLI
              </Button>
              <Button
                type="button"
                size="sm"
                :variant="mcp.activeSnippetTab === 'headers' ? 'default' : 'ghost'"
                @click="mcp.activeSnippetTab = 'headers'"
              >
                HTTP Headers
              </Button>
              <Button
                type="button"
                size="sm"
                :variant="mcp.activeSnippetTab === 'curl' ? 'default' : 'ghost'"
                @click="mcp.activeSnippetTab = 'curl'"
              >
                cURL Test
              </Button>
            </div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              data-testid="copy-snippet-btn"
              @click="mcp.copyText('snippet', mcp.snippetContent)"
            >
              <Check v-if="mcp.copiedKey === 'snippet'" class="size-4 text-emerald-500" />
              <Copy v-else class="size-4" />
              <span>{{ mcp.copiedKey === 'snippet' ? (mcp.isVi ? 'Đã chép Config' : 'Copied') : mcp.isVi ? 'Copy Config' : 'Copy Config' }}</span>
            </Button>
          </div>
          <pre
            data-testid="mcp-config-snippet"
            class="overflow-x-auto rounded-lg border border-border bg-muted/40 p-4 font-mono text-xs leading-relaxed"
          ><code>{{ mcp.snippetContent }}</code></pre>
        </div>
      </CardContent>
    </Card>
  </div>
</template>
