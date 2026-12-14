<script setup lang="ts">
import { BookOpen } from '@lucide/vue'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'

import type { KnowledgeMcp } from './useKnowledgeMcp'

defineProps<{ mcp: KnowledgeMcp }>()

</script>

<template>
  <Card>
    <CardHeader>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div>
          <CardTitle class="flex items-center gap-2">
            <BookOpen class="size-5 text-emerald-500" />
            <span>{{ mcp.isVi ? 'Danh sách Công cụ Knowledge MCP' : 'Exposed Knowledge MCP Tools' }}</span>
          </CardTitle>
          <CardDescription class="mt-1">
            {{
              mcp.isVi
                ? 'Tất cả JSON Schema của công cụ đều đã được chuẩn hóa tự động để tương thích với ExternalMcpClient và các MCP Client tiêu chuẩn.'
                : 'All tool JSON schemas are automatically sanitized for full compatibility with ExternalMcpClient and standard MCP clients.'
            }}
          </CardDescription>
        </div>
        <div class="flex gap-1.5">
          <Button
            type="button"
            size="sm"
            :variant="mcp.toolFilter === 'all' ? 'default' : 'outline'"
            @click="mcp.toolFilter = 'all'"
          >
            {{ mcp.isVi ? 'Tất cả' : 'All' }} ({{ mcp.state?.tools.length ?? 0 }})
          </Button>
          <Button
            type="button"
            size="sm"
            :variant="mcp.toolFilter === 'read_only' ? 'default' : 'outline'"
            @click="mcp.toolFilter = 'read_only'"
          >
            Read-Only ({{ mcp.state?.read_only_tools_count ?? 0 }})
          </Button>
          <Button
            type="button"
            size="sm"
            :variant="mcp.toolFilter === 'read_write' ? 'default' : 'outline'"
            @click="mcp.toolFilter = 'read_write'"
          >
            Write / Ingest ({{ (mcp.state?.read_write_tools_count ?? 0) - (mcp.state?.read_only_tools_count ?? 0) }})
          </Button>
        </div>
      </div>
    </CardHeader>
    <CardContent>
      <div class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
        <div
          v-for="tool in mcp.filteredTools"
          :key="tool.name"
          class="flex flex-col justify-between gap-2 rounded-lg border border-border p-3.5 text-sm"
        >
          <div class="space-y-1.5">
            <div class="flex items-center justify-between gap-2">
              <code class="font-mono text-xs font-bold text-studio-violet">{{ tool.name }}</code>
              <Badge :variant="tool.access === 'read_only' ? 'secondary' : 'default'">
                {{ tool.access === 'read_only' ? 'Read-Only' : 'Write' }}
              </Badge>
            </div>
            <p class="text-xs leading-relaxed text-muted-foreground">
              {{ tool.description }}
            </p>
          </div>
        </div>
      </div>
    </CardContent>
  </Card>
</template>
