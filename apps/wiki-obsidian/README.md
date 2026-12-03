# Wiki Agent (plugin Obsidian)

Plugin Obsidian mang mô hình [LLM Wiki](../../docs/llm-wiki.md) vào vault: chat hỏi đáp có trích dẫn, và agent đọc, viết, ingest, lint file Markdown. ID plugin: `wiki-agent`. Thiết kế đầy đủ: [docs/obsidian-plugin/README.md](../../docs/obsidian-plugin/README.md).

Thuần TypeScript + Vue, **không có Rust hay sidecar**. Agent loop chạy trong plugin và gọi LLM qua API tương thích OpenAI (`POST {baseUrl}/chat/completions`, dùng `requestUrl` của Obsidian nên chạy được cả mobile). UI chat dùng chung `WikiChatPanel.vue` của [`@vela/knowledge-ui`](../../packages/knowledge-ui/README.md).

## Tính năng

- **Chat** hai chế độ: *Hỏi* (chỉ tool đọc) và *Agent* (thêm tool ghi). Ghim file, trích dẫn nguồn.
- **Ingest:** lệnh *Ingest file hiện tại* xử lý file trong `sources/`, viết trang tóm tắt, cập nhật `index.md` và `log.md`.
- **Lint:** lệnh *Lint wiki* kiểm tất định (không gọi LLM): nguồn chưa ingest, link gãy, trang mồ côi, thiếu frontmatter.
- **Duyệt ghi:** mọi ghi/sửa/xóa của agent mở hộp thoại có diff; có thể bật tự duyệt trong cài đặt.
- Obsidian sở hữu vault: mọi đọc/ghi qua `app.vault`.

Tên tool giữ nguyên với `llm-wiki-rs` (`wiki_get`, `wiki_query`, `wiki_multi_get`, `wiki_graph_neighbors`, `wiki_tree`...), nên vault do server tạo vẫn mở được.

## Bố cục vault

```text
<root>/            gốc cấu hình được (mặc định: gốc vault)
  SCHEMA.md        quy ước, agent đọc mỗi lượt
  sources/         nguồn thô
  wiki/            index.md, log.md, sources/, entities/, concepts/, syntheses/
  chats/           hội thoại đã lưu
```

## Cài đặt (cấu hình)

`baseUrl` (mặc định `https://api.openai.com/v1`), `model`, `apiKey`, `rootDir`, `sourcesDir`, `wikiDir`, `chatsDir`, `language`, `maxSteps` (12), `ingestMaxSteps` (30), `autoApproveWrites`.

API key lưu bằng `app.secretStorage` nếu Obsidian hỗ trợ, nếu không nằm trong `data.json` của plugin. **Đừng commit `.obsidian/plugins/wiki-agent/data.json`** khi vault đồng bộ bằng Git.

## Build và cài thử

Plugin **không** nằm trong npm workspace gốc; có `package-lock.json` và `.npmrc` riêng (npm 11 gặp lỗi khi giải peer dependency).

```bash
scripts/agent-test.sh run -- npm --prefix apps/wiki-obsidian install
scripts/agent-test.sh run -- npm --prefix apps/wiki-obsidian run build
scripts/agent-test.sh run -- npm --prefix apps/wiki-obsidian test
scripts/agent-test.sh run -- npm --prefix apps/wiki-obsidian run typecheck
```

Chép `main.js`, `manifest.json`, `styles.css` vào `<vault>/.obsidian/plugins/wiki-agent/`, bật plugin, điền Base URL, model, API key, rồi chạy lệnh *Wiki Agent: Khởi tạo cấu trúc wiki*. `styles.css` là output build từ `src/styles.css`; sửa nguồn rồi build lại.

## Cấu trúc mã

```text
src/main.ts, settings.ts
src/core/        không import `obsidian`; agent, tools, wiki (BM25 trong bộ nhớ), lint, prompts; test bằng vitest
src/obsidian/    chatView, ChatPanel.vue, confirmModal, vaultPort (VaultPort), llmClient (LlmClient)
```

Hai seam, mỗi seam có adapter thật và giả: `VaultPort` (`ObsidianVault` / `MemoryVault`) và `LlmClient` (`OpenAiCompatClient` / client kịch bản).

## Giới hạn

Chưa stream câu trả lời; tìm kiếm là BM25 trong bộ nhớ (chưa vector/rerank); chưa có `wiki_metadata`, `wiki_status`, subagent, ingest chunk cho nguồn dài. Số bước tool mỗi lượt và kết quả tool (cắt 12 000 ký tự) có giới hạn; đường dẫn tool chỉ trong `sources/`, `wiki/` hoặc `SCHEMA.md`. Chưa được chạy thử trong Obsidian thật (mobile, đổi theme, duyệt ghi, ingest với model thật).
