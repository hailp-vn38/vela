# Knowledge UI

Thành phần giao diện Knowledge (Vue 3) của Vela Studio (`apps/admin-web`).

## Ý tưởng chính: seam `KnowledgeBackend`

UI không biết dữ liệu đến từ đâu. Mọi truy cập đi qua interface `KnowledgeBackend` (`knowledgeBackend.ts`):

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
| HTTP (Admin API) | `src/pages/knowledge` | Studio, nói chuyện với `vela-server` |
| `MemoryKnowledgeBackend` | thư mục này | Test |

`AdminKnowledgeBackend` bổ sung các route chỉ có ở Admin (nguồn, biểu đồ...). Đồng bộ git dùng seam `SyncBackend` riêng (`sync.ts`) với adapter HTTP admin.

## Nội dung

- `KnowledgePage.vue`, `KnowledgeNoteView.vue`, `KnowledgeMarkdownEditor.vue`: trang, xem và soạn Markdown.
- `KnowledgeGraph.vue`: đồ thị (Cytoscape).
- `WikiChatPanel.vue`, `chat.ts`: panel chat Wiki dùng chung.
- `KnowledgeSyncPanel.vue`, `KnowledgeSyncBadge.vue`: UI đồng bộ git.
- `mermaidRenderer.ts`, `tradingChartRenderer.ts`, `tradingChartSvgEngine.ts`: render Mermaid và biểu đồ nhúng.
- `useKnowledgeWorkspace`, `useDragReorder`, `lib/markdown`, `i18n.ts`, `styles/`.

## Dùng

Import qua alias `@/knowledge`: `@/knowledge` (index), `@/knowledge/chat`, `@/knowledge/KnowledgePage.vue`, `@/knowledge/lib/markdown`...

## Quy tắc

- Không import phần còn lại của `admin-web` (`@/...`), `vue-router` hay `pinia`; có test `boundary.test.ts` kiểm ranh giới.
- Seam không rò rỉ: nhận adapter qua tham số (provide/inject), không gọi `fetch` hay API Tauri trực tiếp trong component.

## Test

Test chạy cùng `admin-web`:

```bash
scripts/agent-test.sh run -- npm --workspace vela-admin-web test -- src/knowledge
```
