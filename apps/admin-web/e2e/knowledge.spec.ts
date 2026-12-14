import { expect, test } from '@playwright/test'

test('Knowledge page loads and switches between Wiki and Raw trees', async ({ page }) => {
  await page.route('**/api/admin/**', async route => {
    const url = new URL(route.request().url())
    const path = url.pathname
    if (path.endsWith('/tree')) {
      const space = url.searchParams.get('space') ?? 'wiki'
      const isRaw = space === 'raw'
      return route.fulfill({ json: { items: [{
        type: 'file',
        space,
        path: isRaw ? 'raw/field-note.md' : 'wiki/wiki-file.md',
        name: isRaw ? 'field-note.md' : 'wiki-file.md',
        editable: true,
        ...(!isRaw ? { id: 'wiki_demo', revision: 1, status: 'verified' } : {}),
      }] } })
    }
    if (path.endsWith('/index')) {
      return route.fulfill({ json: { health: 'ready', document_count: 1, last_complete_scan_at: null } })
    }
    if (path.endsWith('/sources')) return route.fulfill({ json: { items: [] } })
    if (path.endsWith('/conversations')) return route.fulfill({ json: { items: [] } })
    if (path.endsWith('/graph')) return route.fulfill({ json: { nodes: [], edges: [], unresolved: [] } })
    if (path.endsWith('/notifications/stream')) {
      return route.fulfill({ contentType: 'text/event-stream', body: '' })
    }
    if (path.endsWith('/notifications/settings')) {
      return route.fulfill({ json: { enabled: false } })
    }
    if (path.endsWith('/notifications')) return route.fulfill({ json: { items: [], total: 0 } })
    if (path.endsWith('/agents') || path.endsWith('/templates') || path.endsWith('/providers') || path.endsWith('/devices')) {
      return route.fulfill({ json: { items: [], total: 0 } })
    }
    if (path.endsWith('/raw/files')) {
      return route.fulfill({ json: { path: 'raw/field-note.md', body: '# Field Note\n\nSaved from the Raw tree.', sha256: 'raw-1' } })
    }
    if (path.includes('/pages/')) {
      return route.fulfill({ json: {
        id: 'wiki/wiki-file.md',
        title: 'Wiki Demo',
        body: '# Wiki Demo\n\nRendered by the shared Knowledge reader.',
        status: 'verified',
        revision: 1,
        source_ref: null,
      } })
    }
    if (path.endsWith('/pages')) return route.fulfill({ json: { items: [], next_cursor: null } })
    return route.fulfill({ status: 404, json: { error: 'unexpected_test_route', path } })
  })

  await page.addInitScript(() => localStorage.setItem('voice-agent-admin-token', 'e2e-admin-token'))
  await page.goto('/knowledge')
  await expect(page.locator('.doc h1')).toHaveText('Wiki Demo')
  await expect(page.locator('.markdown-body')).toContainText('shared Knowledge reader')

  await page.getByRole('tab', { name: 'File' }).click()
  await page.getByRole('treeitem', { name: 'field-note' }).click()
  await expect(page.locator('.markdown-body h1')).toHaveText('Field Note')
  await expect(page.locator('.markdown-body')).toContainText('Saved from the Raw tree')

  await page.getByRole('tab', { name: 'Knowledge' }).click()
  await expect(page.getByRole('treeitem', { name: 'Wiki Demo' })).toBeVisible()
})

test('Knowledge explorer virtualizes a 5,000-file tree and scrolls to its last file', async ({ page }) => {
  const wikiFiles = [{ type: 'folder', space: 'wiki', path: 'wiki/large', name: 'large', editable: true }, ...Array.from({ length: 5_000 }, (_, index) => {
    const name = `note-${String(index).padStart(4, '0')}.md`
    const path = `wiki/large/${name}`
    return { type: 'file', space: 'wiki', path, name, id: path, editable: true, revision: 1, status: 'verified' }
  })]
  let treeCalls = 0
  let savedBody = '# Note 0000\n\nOriginal text.'
  let revision = 1

  await page.route('**/api/admin/**', async route => {
    const url = new URL(route.request().url())
    const path = url.pathname
    if (path.endsWith('/tree')) {
      treeCalls++
      const space = url.searchParams.get('space') ?? 'wiki'
      return route.fulfill({ json: { items: space === 'wiki' ? wikiFiles : [] } })
    }
    if (path.endsWith('/index')) return route.fulfill({ json: { health: 'ready', document_count: 5_000, last_complete_scan_at: null } })
    if (path.endsWith('/sources')) return route.fulfill({ json: { items: [] } })
    if (path.endsWith('/conversations')) return route.fulfill({ json: { items: [] } })
    if (path.endsWith('/graph')) return route.fulfill({ json: { nodes: [], edges: [], unresolved: [] } })
    if (path.endsWith('/events')) return route.abort()
    if (path.endsWith('/notifications/stream')) {
      return route.fulfill({ contentType: 'text/event-stream', body: 'event: ready\ndata: {}\n\n' })
    }
    if (path.endsWith('/notifications/settings')) return route.fulfill({ json: { enabled: false } })
    if (path.endsWith('/notifications')) return route.fulfill({ json: { items: [], total: 0 } })
    if (path.endsWith('/agents') || path.endsWith('/templates') || path.endsWith('/providers') || path.endsWith('/devices')) {
      return route.fulfill({ json: { items: [], total: 0 } })
    }
    if (path.includes('/pages/')) {
      const id = decodeURIComponent(path.slice(path.lastIndexOf('/pages/') + '/pages/'.length))
      if (route.request().method() === 'PUT') {
        savedBody = (route.request().postDataJSON() as { body?: string }).body ?? savedBody
        revision++
      }
      return route.fulfill({ json: {
        id, title: 'Note 0000', body: savedBody, status: 'verified', revision, source_ref: null, relative_path: id,
      } })
    }
    if (path.endsWith('/pages')) return route.fulfill({ json: { items: [], next_cursor: null } })
    return route.fulfill({ status: 404, json: { error: 'unexpected_test_route', path } })
  })

  await page.addInitScript(() => {
    localStorage.setItem('voice-agent-admin-token', 'e2e-admin-token')
    localStorage.setItem('voice-agent-knowledge-explorer-state-v1', JSON.stringify({ wiki: { openFolders: [], selectedPath: 'wiki' } }))
  })
  await page.goto('/knowledge')
  const tree = page.locator('.tree-holder')
  const treeItems = tree.getByRole('treeitem')
  await expect(tree.getByRole('treeitem', { name: 'large' })).toBeVisible()
  const panelHeight = await tree.evaluate(element => element.clientHeight)
  expect(panelHeight).toBeGreaterThan(0)
  expect(panelHeight).toBeLessThan(1_000)
  expect(await treeItems.count()).toBeLessThan(80)

  await tree.getByRole('treeitem', { name: 'large' }).click()
  const dimensions = await tree.evaluate(element => ({ clientHeight: element.clientHeight, scrollHeight: element.scrollHeight }))
  expect(dimensions.scrollHeight).toBeGreaterThan(dimensions.clientHeight)
  await expect(tree.getByRole('treeitem', { name: 'note-0000' })).toBeVisible()
  expect(await treeItems.count()).toBeLessThan(80)

  await tree.getByRole('treeitem', { name: 'note-0000' }).click()
  await page.getByRole('button', { name: 'Edit Wiki draft' }).click()
  await page.getByRole('textbox', { name: 'Markdown editor' }).fill('# Note 0000\n\nEdited by the virtual tree E2E.')
  await page.getByRole('button', { name: 'Save draft' }).click()
  await expect.poll(() => revision).toBe(2)
  expect(savedBody).toContain('Edited by the virtual tree E2E.')
  expect(treeCalls).toBe(1)
  await expect(tree.getByRole('treeitem', { name: 'large' })).toHaveAttribute('aria-expanded', 'true')
  expect(await treeItems.count()).toBeLessThan(80)

  await tree.evaluate(element => { element.scrollTop = element.scrollHeight })
  await expect(tree.getByRole('treeitem', { name: 'note-4999' })).toBeVisible()
  expect(treeCalls).toBe(1)
  expect(await treeItems.count()).toBeLessThan(80)
})
