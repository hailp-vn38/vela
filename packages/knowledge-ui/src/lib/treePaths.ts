import type { TreeSpace } from '../useKnowledgeWorkspace'

export type TreeNode = {
  type: 'file' | 'folder'
  space: TreeSpace
  path: string
  name: string
  editable: boolean
  id?: string
  revision?: number
  status?: string
  has_staged_draft?: boolean
  [key: string]: unknown
}

export type TreePathChange = { space: TreeSpace; path: string; node: TreeNode | null }

export type KnowledgeTreeEvent = {
  type: 'changed' | 'external' | 'reindexed'
  paths?: string[]
  truncated?: boolean
}

/** Above this many paths one tree request is cheaper than reading every changed file. */
export const MAX_INCREMENTAL_TREE_PATHS = 50

/**
 * External events include non-Markdown files, which cannot be read incrementally. An event
 * with no paths that is not truncated changed only the index, so the tree stays as it is.
 */
export function requiresFullTreeRefresh(event: KnowledgeTreeEvent): boolean {
  const paths = event.paths ?? []
  return event.type === 'reindexed'
    || event.truncated === true
    || paths.length > MAX_INCREMENTAL_TREE_PATHS
    || (event.type === 'external' && paths.some(path => !path.toLowerCase().endsWith('.md')))
}

const treeSpaceOrder: Record<TreeSpace, number> = { raw: 0, wiki: 1, drafts: 2 }

/** Applies file path hints to a flat physical folder tree without reading the vault. */
export function applyTreePaths(current: TreeNode[], changes: TreePathChange[]): TreeNode[] {
  const nodes = new Map<string, TreeNode>(current.map(node => [`${node.space}:${node.path}`, node] as const))

  for (const change of changes) {
    const key = `${change.space}:${change.path}`
    if (!change.node) {
      for (const [nodeKey, node] of nodes) {
        if (node.space === change.space && (node.path === change.path || node.path.startsWith(`${change.path}/`))) {
          nodes.delete(nodeKey)
        }
      }
      let parentPath = parentPathOf(change.path)
      while (parentPath && parentPath !== change.space) {
        const parentKey = `${change.space}:${parentPath}`
        const parent = nodes.get(parentKey)
        if (parent?.type !== 'folder') break
        const hasChild = [...nodes.values()].some(node => node.space === change.space
          && node.path.startsWith(`${parentPath}/`))
        if (hasChild) break
        nodes.delete(parentKey)
        parentPath = parentPathOf(parentPath)
      }
      continue
    }

    const parts = change.path.split('/')
    for (let index = 1; index < parts.length - 1; index++) {
      const path = parts.slice(0, index + 1).join('/')
      const folderKey = `${change.space}:${path}`
      if (!nodes.has(folderKey)) {
        nodes.set(folderKey, {
          type: 'folder', space: change.space, path,
          name: parts[index]!, editable: change.node.editable,
        })
      }
    }
    nodes.set(key, change.node)
  }

  const byPath = [...nodes.values()]
  return byPath.sort((left, right) => compareTreeNodes(left, right, nodes))
}

function parentPathOf(path: string): string {
  return path.slice(0, path.lastIndexOf('/'))
}

function compareTreeNodes(left: TreeNode, right: TreeNode, nodes: Map<string, TreeNode>): number {
  const spaceOrder = treeSpaceOrder[left.space] - treeSpaceOrder[right.space]
  if (spaceOrder !== 0) return spaceOrder

  const leftParts = left.path.split('/')
  const rightParts = right.path.split('/')
  const sharedLength = Math.min(leftParts.length, rightParts.length)
  for (let index = 0; index < sharedLength; index++) {
    const leftPath = leftParts.slice(0, index + 1).join('/')
    const rightPath = rightParts.slice(0, index + 1).join('/')
    const leftNode = nodes.get(`${left.space}:${leftPath}`)
    const rightNode = nodes.get(`${right.space}:${rightPath}`)
    const leftTypeOrder = leftNode?.type === 'folder' ? 0 : 1
    const rightTypeOrder = rightNode?.type === 'folder' ? 0 : 1
    if (leftTypeOrder !== rightTypeOrder) return leftTypeOrder - rightTypeOrder
    if (leftParts[index] !== rightParts[index]) return leftParts[index]! < rightParts[index]! ? -1 : 1
  }
  return leftParts.length - rightParts.length
}
