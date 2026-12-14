<script setup lang="ts">
import KnowledgeMcpConfigForm from './KnowledgeMcpConfigForm.vue'
import KnowledgeMcpConnection from './KnowledgeMcpConnection.vue'
import KnowledgeMcpTokens from './KnowledgeMcpTokens.vue'
import KnowledgeMcpTools from './KnowledgeMcpTools.vue'
import { useKnowledgeMcp } from './useKnowledgeMcp'

const mcp = useKnowledgeMcp()
</script>

<template>
  <section class="space-y-4" data-knowledge-mcp>
    <KnowledgeMcpConnection :mcp="mcp" />
    <div class="grid gap-6 lg:grid-cols-2">
      <KnowledgeMcpTokens :mcp="mcp" />
      <KnowledgeMcpConfigForm :mcp="mcp" />
    </div>
    <KnowledgeMcpTools :mcp="mcp" />
  </section>
</template>
