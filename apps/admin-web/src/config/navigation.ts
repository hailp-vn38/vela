import { BookOpen, Bot, Boxes, Braces, Brain, ClipboardList, Cpu, FolderOpen, LayoutDashboard, LayoutTemplate, Mic, Network, Newspaper, Server, Workflow } from '@lucide/vue'

import type { MessageKey } from '@/i18n/messages'

export const navigationGroups = [
  {
    // Overview is the landing page; it stands alone without a group heading.
    label: null,
    items: [{ label: 'nav.overview', to: '/overview', icon: LayoutDashboard }],
  },
  {
    label: 'nav.group.agent',
    items: [
      { label: 'nav.agents', to: '/agents', icon: Bot },
      { label: 'nav.templates', to: '/templates', icon: LayoutTemplate },
      { label: 'nav.knowledge', to: '/knowledge', icon: BookOpen },
      { label: 'nav.memory', to: '/memory', icon: Brain },
    ],
  },
  {
    label: 'nav.group.activity',
    items: [
      { label: 'nav.jobs', to: '/jobs', icon: ClipboardList },
      { label: 'nav.news', to: '/news', icon: Newspaper },
      { label: 'nav.artifacts', to: '/artifacts', icon: FolderOpen },
    ],
  },
  {
    label: 'nav.group.voice',
    items: [
      { label: 'nav.devices', to: '/devices', icon: Cpu },
      { label: 'nav.speakers', to: '/speakers', icon: Mic },
    ],
  },
  {
    label: 'nav.group.infrastructure',
    items: [
      { label: 'nav.providers', to: '/providers', icon: Boxes },
      { label: 'nav.llmGateway', to: '/llm-gateway', icon: Network },
      { label: 'nav.inferenceApi', to: '/inference-api', icon: Braces },
      { label: 'nav.mcp', to: '/mcp', icon: Workflow },
      { label: 'nav.system', to: '/system', icon: Server },
    ],
  },
] as const satisfies readonly {
  label: MessageKey | null
  items: readonly { label: MessageKey; to: string; icon: unknown }[]
}[]

/** Backward-compatible flat list for existing consumers. */
export const navigation: readonly { label: MessageKey; to: string; icon: unknown }[] = navigationGroups.flatMap(
  (group) => [...group.items] as { label: MessageKey; to: string; icon: unknown }[],
)
