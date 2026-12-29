/**
 * Node sizing for the knowledge graph, in the style of Obsidian: a note with
 * more links draws a bigger dot.
 *
 * A node's degree is the number of distinct notes it links to or is linked
 * from, so `A → B` plus `B → A` counts once and repeated links count once.
 * Self-links and edges to nodes outside `nodeIds` are ignored.
 *
 * Size grows with the square root of degree, relative to the busiest node in
 * the graph, so hubs stand out whatever the absolute link counts are. The
 * reference degree never drops below `minReferenceDegree`, which keeps a small
 * graph whose busiest node has two links from drawing that node at full size.
 */
export type NodeSizeRange = {
  /** Diameter in pixels of a node with no links. */
  min: number
  /** Diameter in pixels of the busiest node. */
  max: number
  /** Lower bound for the degree that maps to `max`. Defaults to 6. */
  minReferenceDegree?: number
}

export type EdgeEnds = { source_id: string; target_id: string }

export function nodeDegrees(nodeIds: Iterable<string>, edges: Iterable<EdgeEnds>): Map<string, number> {
  const neighbours = new Map<string, Set<string>>()
  for (const id of nodeIds) neighbours.set(id, new Set())
  for (const { source_id: s, target_id: t } of edges) {
    if (s === t) continue
    const fromSource = neighbours.get(s)
    const fromTarget = neighbours.get(t)
    if (!fromSource || !fromTarget) continue
    fromSource.add(t)
    fromTarget.add(s)
  }
  return new Map([...neighbours].map(([id, set]) => [id, set.size]))
}

export function nodeSizes(degrees: Map<string, number>, range: NodeSizeRange): Map<string, number> {
  const { min, max, minReferenceDegree = 6 } = range
  let busiest = 0
  for (const degree of degrees.values()) busiest = Math.max(busiest, degree)
  const reference = Math.max(busiest, minReferenceDegree, 1)
  const sizes = new Map<string, number>()
  for (const [id, degree] of degrees) {
    const t = Math.sqrt(Math.min(degree, reference) / reference)
    sizes.set(id, min + (max - min) * t)
  }
  return sizes
}
