import { describe, expect, it } from 'vitest'
import { nodeDegrees, nodeSizes } from './graphNodeSize'

const edge = (source_id: string, target_id: string) => ({ source_id, target_id })

describe('nodeDegrees', () => {
  it('counts distinct neighbours, ignoring direction, duplicates, self-links and unknown nodes', () => {
    const degrees = nodeDegrees(['a', 'b', 'c', 'd'], [
      edge('a', 'b'),
      edge('b', 'a'),
      edge('a', 'b'),
      edge('a', 'c'),
      edge('a', 'a'),
      edge('a', 'missing'),
    ])
    expect(Object.fromEntries(degrees)).toEqual({ a: 2, b: 1, c: 1, d: 0 })
  })
})

describe('nodeSizes', () => {
  it('draws the busiest node at max and an unlinked node at min', () => {
    const sizes = nodeSizes(new Map([['hub', 20], ['leaf', 1], ['lonely', 0]]), { min: 10, max: 50 })
    expect(sizes.get('hub')).toBe(50)
    expect(sizes.get('lonely')).toBe(10)
    expect(sizes.get('leaf')!).toBeGreaterThan(10)
    expect(sizes.get('leaf')!).toBeLessThan(25)
  })

  it('grows monotonically with degree', () => {
    const sizes = nodeSizes(new Map([['a', 1], ['b', 3], ['c', 9]]), { min: 8, max: 40 })
    expect(sizes.get('a')!).toBeLessThan(sizes.get('b')!)
    expect(sizes.get('b')!).toBeLessThan(sizes.get('c')!)
  })

  it('keeps a small graph from inflating its busiest node to full size', () => {
    const sizes = nodeSizes(new Map([['a', 2], ['b', 1]]), { min: 10, max: 50, minReferenceDegree: 8 })
    expect(sizes.get('a')).toBe(30)
  })

  it('gives every node min size when nothing is linked', () => {
    const sizes = nodeSizes(new Map([['a', 0], ['b', 0]]), { min: 12, max: 40 })
    expect([...sizes.values()]).toEqual([12, 12])
  })
})
