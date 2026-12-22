/** Every System page, in the order the section navigation shows them. */
export const SYSTEM_PAGE_GROUPS = [
  ['overview', 'monitor', 'runtime', 'logs', 'transport'],
  ['assistant', 'mcp', 'notifications'],
  ['settings', 'security', 'backup'],
] as const

export type SystemPage = (typeof SYSTEM_PAGE_GROUPS)[number][number]
