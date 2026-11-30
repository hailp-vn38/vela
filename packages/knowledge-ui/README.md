# @vela/knowledge-ui

Thành phần giao diện Knowledge (Vue 3) dùng chung giữa Vela Studio (`apps/admin-web`), Wiki Desktop và plugin Obsidian. Gói nội bộ (`private`), không phát hành lên npm.

## Ý tưởng chính: seam `KnowledgeBackend`

UI không biết dữ liệu đến từ đâu. Mọi truy cập đi qua interface `KnowledgeBackend` (`src/knowledgeBackend.ts`):

```ts
interface KnowledgeBackend {
  capabilities: { chat: boolean; write?: boolean }
  sync?: SyncBackend
  tree(scope), read(path, window?), search(query, options?), graph(focus?),
  status(), apply(change), onChange(listener)
}
```

| Adapter | Ở đâu | Dùng cho |
| --- | --- | --- |
| HTTP (Admin API) | `apps/admin-web` | Studio, nói chuyện với `vela-server` |
| `TauriBackend` | `apps/wiki-desktop/src/tauriBackend.ts` | App desktop, gọi lệnh Tauri |
| `MemoryKnowledgeBackend` | gói này | Test (plugin Obsidian có adapter riêng qua `VaultPort`) |

`AdminKnowledgeBackend` bổ sung các route chỉ có ở Admin (nguồn, biểu đồ...). Đồng bộ git dùng seam `SyncBackend` riêng (`sync.ts`) với hai adapter Tauri và HTTP admin.

## Nội dung

- `KnowledgePage.vue`, `KnowledgeNoteView.vue`, `KnowledgeMarkdownEditor.vue`: trang, xem và soạn Markdown.
- `KnowledgeGraph.vue`: đồ thị (Cytoscape).
- `WikiChatPanel.vue`, `chat.ts`: panel chat Wiki dùng chung.
- `KnowledgeSyncPanel.vue`, `KnowledgeSyncBadge.vue`: UI đồng bộ git.
- `mermaidRenderer.ts`, `tradingChartRenderer.ts`, `tradingChartSvgEngine.ts`: render Mermaid và biểu đồ nhúng.
- `useKnowledgeWorkspace`, `useDragReorder`, `lib/markdown`, `i18n.ts`, `styles/`.

## Dùng

Package xuất qua `exports` trong `package.json` (`.`, `./chat`, `./integration`, `./i18n`, `./lib/markdown`, `./styles/*`, một số `./components/*`). Ứng dụng phải cài các peer dependency: `vue`, `@lucide/vue`, `class-variance-authority`, `cytoscape`. Trong npm workspace gốc:

```jsonc
"dependencies": { "@vela/knowledge-ui": "0.1.0" }
```

Plugin Obsidian (ngoài workspace) tham chiếu bằng `file:../../packages/knowledge-ui`.

## Quy tắc

- Không import từ `apps/*`; có test `package-boundary.test.ts` kiểm ranh giới.
- Seam không rò rỉ: nhận adapter qua tham số (provide/inject), không gọi `fetch` hay API Tauri trực tiếp trong component.

## Test

Chạy bằng cấu hình Vitest của `admin-web`:

```bash
scripts/agent-test.sh run -- npm --workspace @vela/knowledge-ui test
```

Xem thêm [docs/wiki-desktop/ui-reuse.md](../../docs/wiki-desktop/ui-reuse.md).
