import { BookOpen, Bot, Boxes, Braces, ClipboardList, Cpu, LayoutDashboard, Network, Newspaper, Server } from '@lucide/vue'

import type { MessageKey } from '@/i18n/messages'

export const navigationGroups = [
  {
    // Overview is the landing page; it stands alone without a group heading.
    label: null,
    items: [{ label: 'nav.overview', to: '/overview', icon: LayoutDashboard }],
  },
  {
    // Templates, Speakers and MCP Servers are opened from an Agent; Memory and Firmware from Devices.
    label: 'nav.group.voice',
    items: [
      { label: 'nav.agents', to: '/agents', icon: Bot, also: ['/templates', '/speakers', '/mcp'] },
      { label: 'nav.devices', to: '/devices', icon: Cpu, also: ['/memory', '/firmware'] },
    ],
  },
  {
    label: 'nav.group.activity',
    items: [
      { label: 'nav.jobs', to: '/jobs', icon: ClipboardList },
      { label: 'nav.news', to: '/news', icon: Newspaper },
      { label: 'nav.knowledge', to: '/knowledge', icon: BookOpen },
    ],
  },
  {
    // Models are opened from Providers.
    label: 'nav.group.infrastructure',
    items: [
      { label: 'nav.providers', to: '/providers', icon: Boxes, also: ['/models'] },
      { label: 'nav.llmGateway', to: '/llm-gateway', icon: Network },
      { label: 'nav.inferenceApi', to: '/inference-api', icon: Braces },
      { label: 'nav.system', to: '/system', icon: Server },
    ],
  },
] as const satisfies readonly {
  label: MessageKey | null
  /** Other top-level paths whose pages keep this item selected. */
  items: readonly { label: MessageKey; to: string; icon: unknown; also?: readonly string[] }[]
}[]

/** Backward-compatible flat list for existing consumers. */
export const navigation: readonly { label: MessageKey; to: string; icon: unknown }[] = navigationGroups.flatMap(
  (group) => [...group.items] as { label: MessageKey; to: string; icon: unknown }[],
)
