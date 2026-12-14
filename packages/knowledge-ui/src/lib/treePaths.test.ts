import { describe, expect, it } from 'vitest'
import { applyTreePaths, MAX_INCREMENTAL_TREE_PATHS, requiresFullTreeRefresh } from './treePaths'

describe('requiresFullTreeRefresh', () => {
  it('reloads the tree for external attachments but keeps Markdown and local folder changes incremental', () => {
    expect(requiresFullTreeRefresh({ type: 'external', paths: ['wiki/assets/diagram.PNG'] })).toBe(true)
    expect(requiresFullTreeRefresh({ type: 'external', paths: ['wiki/entities/rust.md'] })).toBe(false)
    expect(requiresFullTreeRefresh({ type: 'changed', paths: ['wiki/new-folder'] })).toBe(false)
  })

  it('leaves the tree alone for index-only events and reloads it for resyncs and large batches', () => {
    expect(requiresFullTreeRefresh({ type: 'external', paths: [] })).toBe(false)
    expect(requiresFullTreeRefresh({ type: 'external', paths: [], truncated: true })).toBe(true)
    const many = Array.from({ length: MAX_INCREMENTAL_TREE_PATHS + 1 }, (_, index) => `wiki/note-${index}.md`)
    expect(requiresFullTreeRefresh({ type: 'changed', paths: many })).toBe(true)
    expect(requiresFullTreeRefresh({ type: 'changed', paths: many.slice(1) })).toBe(false)
  })
})

describe('applyTreePaths', () => {
  it('adds a file and its missing physical folders to the selected space', () => {
    const tree = applyTreePaths([
      { type: 'folder', space: 'wiki', path: 'wiki', name: 'wiki', editable: true },
    ], [{
      space: 'wiki',
      path: 'wiki/Plants/Herbs/basil.md',
      node: { type: 'file', space: 'wiki', path: 'wiki/Plants/Herbs/basil.md', name: 'basil.md', editable: true, id: 'wiki/Plants/Herbs/basil.md' },
    }])

    expect(tree.map(node => [node.path, node.type])).toEqual([
      ['wiki', 'folder'],
      ['wiki/Plants', 'folder'],
      ['wiki/Plants/Herbs', 'folder'],
      ['wiki/Plants/Herbs/basil.md', 'file'],
    ])
  })

  it('removes empty parent folders when their last file is removed', () => {
    const tree = applyTreePaths([
      { type: 'folder', space: 'wiki', path: 'wiki', name: 'wiki', editable: true },
      { type: 'folder', space: 'wiki', path: 'wiki/Plants', name: 'Plants', editable: true },
      { type: 'folder', space: 'wiki', path: 'wiki/Plants/Herbs', name: 'Herbs', editable: true },
      { type: 'file', space: 'wiki', path: 'wiki/Plants/Herbs/basil.md', name: 'basil.md', editable: true, id: 'wiki/Plants/Herbs/basil.md' },
    ], [{ space: 'wiki', path: 'wiki/Plants/Herbs/basil.md', node: null }])

    expect(tree.map(node => node.path)).toEqual(['wiki'])
  })

  it('renames a file by removing its old path and adding its new path', () => {
    const tree = applyTreePaths([
      { type: 'folder', space: 'wiki', path: 'wiki', name: 'wiki', editable: true },
      { type: 'folder', space: 'wiki', path: 'wiki/Old', name: 'Old', editable: true },
      { type: 'file', space: 'wiki', path: 'wiki/Old/note.md', name: 'note.md', editable: true, id: 'wiki/Old/note.md' },
    ], [
      { space: 'wiki', path: 'wiki/Old/note.md', node: null },
      { space: 'wiki', path: 'wiki/New/renamed.md', node: {
        type: 'file', space: 'wiki', path: 'wiki/New/renamed.md', name: 'renamed.md', editable: true, id: 'wiki/New/renamed.md',
      } },
    ])

    expect(tree.map(node => [node.path, node.type])).toEqual([
      ['wiki', 'folder'],
      ['wiki/New', 'folder'],
      ['wiki/New/renamed.md', 'file'],
    ])
  })
})
