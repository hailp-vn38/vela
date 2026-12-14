<script setup lang="ts">
import { Check, Copy, Eye, EyeOff, KeyRound, Plus, Trash2 } from '@lucide/vue'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { useI18n } from '@/composables/useI18n'
import type { KnowledgeMcp } from './useKnowledgeMcp'

defineProps<{ mcp: KnowledgeMcp }>()

const { formatDateTime } = useI18n()
</script>

<template>
  <!-- Token Management Card -->
  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2">
        <KeyRound class="size-5 text-amber-500" />
        <span>{{ mcp.isVi ? 'Tạo & Quản lý Token truy cập' : 'Create & Manage Access Tokens' }}</span>
      </CardTitle>
      <CardDescription>
        {{
          mcp.isVi
            ? 'Tạo Bearer Token / X-API-Key riêng cho từng Client Agent với quyền Read-Only (chỉ tra cứu) hoặc Read-Write (đọc, ghi Wiki & stage vào sources/).'
            : 'Issue dedicated Bearer / X-API-Key tokens with Read-Only or Read-Write permissions.'
        }}
      </CardDescription>
    </CardHeader>
    <CardContent class="space-y-5">
      <form class="space-y-3 rounded-lg border border-border bg-muted/20 p-4" @submit.prevent="mcp.handleCreateToken">
        <div class="grid gap-3 sm:grid-cols-2">
          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ mcp.isVi ? 'Tên Token / Agent' : 'Token / Agent Name' }}</span>
            <input
              v-model="mcp.newTokenName"
              type="text"
              required
              maxlength="128"
              data-testid="new-token-name-input"
              class="admin-input w-full"
              :placeholder="mcp.isVi ? 'VD: Claude Code, Cursor Agent...' : 'e.g. Claude Code, Cursor Agent...'"
            />
          </label>
          <label class="space-y-1 text-sm">
            <span class="font-medium">{{ mcp.isVi ? 'Quyền hạn (Scope)' : 'Permission Scope' }}</span>
            <select
              v-model="mcp.newTokenAccess"
              data-testid="new-token-access-select"
              class="admin-input w-full"
            >
              <option value="read_write">
                {{ mcp.isVi ? 'Read-Write (Đọc & Ghi Wiki / Stage Sources)' : 'Read-Write (Full Wiki & Stage Sources)' }}
              </option>
              <option value="read_only">
                {{ mcp.isVi ? 'Read-Only (Chỉ đọc & Tra cứu Wiki)' : 'Read-Only (Query & Read Only)' }}
              </option>
            </select>
          </label>
        </div>
        <label class="block space-y-1 text-sm">
          <span class="font-medium">
            {{ mcp.isVi ? 'Chuỗi Token tùy chọn (Để trống để tự sinh ngẫu nhiên)' : 'Custom Token (Leave blank to auto-generate)' }}
          </span>
          <input
            v-model="mcp.newTokenCustom"
            type="text"
            minlength="8"
            maxlength="512"
            class="admin-input w-full font-mono text-xs"
            :placeholder="mcp.isVi ? 'Tự động sinh kmcp_... nếu để trống' : 'Auto-generates kmcp_... when left empty'"
          />
        </label>
        <Button
          type="submit"
          :disabled="mcp.creatingToken || !mcp.newTokenName.trim()"
          data-testid="create-token-submit-btn"
        >
          <Plus class="size-4" />
          <span>{{ mcp.isVi ? 'Tạo Token mới' : 'Create Token' }}</span>
        </Button>
      </form>

      <!-- Newly Created Token Highlight -->
      <div
        v-if="mcp.newlyCreatedToken"
        data-testid="newly-created-token-banner"
        class="space-y-2 rounded-lg border border-emerald-500/40 bg-emerald-500/10 p-3 text-sm"
      >
        <div class="flex items-center justify-between gap-2">
          <span class="font-semibold text-emerald-700 dark:text-emerald-300">
            {{ mcp.isVi ? `Token mới tạo: ${mcp.newlyCreatedToken.name}` : `Newly created token: ${mcp.newlyCreatedToken.name}` }}
          </span>
          <Button
            type="button"
            size="sm"
            variant="outline"
            @click="mcp.copyText('new_tok', mcp.newlyCreatedToken.token)"
          >
            <Check v-if="mcp.copiedKey === 'new_tok'" class="size-3.5 text-emerald-500" />
            <Copy v-else class="size-3.5" />
            <span>{{ mcp.copiedKey === 'new_tok' ? (mcp.isVi ? 'Đã chép' : 'Copied') : 'Copy' }}</span>
          </Button>
        </div>
        <code class="block break-all rounded bg-background/80 p-2 font-mono text-xs">
          {{ mcp.newlyCreatedToken.token }}
        </code>
      </div>

      <!-- Token List -->
      <div class="space-y-2">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
          {{ mcp.isVi ? 'Danh sách Token hiện có' : 'Existing Tokens' }} ({{ mcp.state?.tokens.length ?? 0 }})
        </h3>
        <p v-if="!mcp.state?.tokens.length" class="rounded-lg border border-dashed p-6 text-center text-sm text-muted-foreground">
          {{ mcp.isVi ? 'Chưa có token nào. Hãy tạo một token ở khung phía trên.' : 'No tokens configured yet. Create one above.' }}
        </p>
        <div v-else class="space-y-2.5">
          <div
            v-for="tok in mcp.state.tokens"
            :key="tok.id"
            data-testid="mcp-token-row"
            class="flex flex-col justify-between gap-3 rounded-lg border border-border p-3 text-sm sm:flex-row sm:items-center"
          >
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-semibold">{{ tok.name }}</span>
                <Badge :variant="tok.access === 'read_write' ? 'default' : 'secondary'">
                  {{ tok.access === 'read_write' ? 'Read-Write' : 'Read-Only' }}
                </Badge>
              </div>
              <p class="break-all font-mono text-xs text-muted-foreground">
                {{ mcp.displayTokenValue(tok) }}
              </p>
              <p v-if="tok.created_at" class="text-[11px] text-muted-foreground">
                {{ formatDateTime(new Date(tok.created_at * 1000)) }}
              </p>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <Button
                v-if="mcp.resolvePlaintextToken(tok)"
                type="button"
                size="sm"
                variant="ghost"
                :title="mcp.revealedTokens[tok.id] ? 'Hide' : 'Show'"
                @click="mcp.toggleReveal(tok.id)"
              >
                <EyeOff v-if="mcp.revealedTokens[tok.id]" class="size-4" />
                <Eye v-else class="size-4" />
              </Button>
              <Button
                v-if="mcp.resolvePlaintextToken(tok)"
                type="button"
                size="sm"
                variant="outline"
                @click="mcp.copyText(`tok_${tok.id}`, mcp.resolvePlaintextToken(tok)!)"
              >
                <Check v-if="mcp.copiedKey === `tok_${tok.id}`" class="size-3.5 text-emerald-500" />
                <Copy v-else class="size-3.5" />
                <span>{{ mcp.copiedKey === `tok_${tok.id}` ? (mcp.isVi ? 'Đã chép' : 'Copied') : 'Copy' }}</span>
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                class="text-destructive hover:text-destructive"
                :disabled="mcp.deletingTokenId === tok.id"
                data-testid="delete-token-btn"
                @click="mcp.handleDeleteToken(tok)"
              >
                <Trash2 class="size-4" />
              </Button>
            </div>
          </div>
        </div>
      </div>
    </CardContent>
  </Card>
</template>
