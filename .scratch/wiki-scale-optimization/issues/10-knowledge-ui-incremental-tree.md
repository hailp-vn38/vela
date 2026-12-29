# 10: `knowledge-ui`: cập nhật cây theo path và virtual scrolling

Status: resolved
Spec: ../spec.md (user story 7)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-3-đọc-và-hiển-thị-chỉ-admin

Không phụ thuộc ticket 09: event `knowledge_changed` hiện đã có `paths` và `truncated`.

## Mục tiêu

Trang Knowledge (`packages/knowledge-ui/src/KnowledgePage.vue`) không nạp lại toàn bộ cây và các phần khác sau mỗi thao tác hay mỗi event, và cây cuộn mượt với hàng nghìn node.

## Phạm vi

- Một hàm thuần (file riêng, không đặt trong `KnowledgePage.vue`) áp dụng danh sách path vào cây đang giữ: thêm, xoá hoặc cập nhật đúng các node đó, kể cả thư mục cha được tạo hoặc trở nên rỗng. Metadata của node mới hoặc vừa sửa lấy cho đúng các path đó, không gọi `treeMetadata` cho cả space.
- Handler `knowledgeBackend.onChange` (trong `onMounted`) hiện gọi `refreshTree`, `refreshHealth`, `refreshGraph` và mở lại trang đang chọn cho mọi event. Đổi thành:
  - `changed`/`external` có `paths`: áp dụng path vào cây; chỉ mở lại trang đang chọn nếu path của nó có trong danh sách; graph và health nạp lại một lần, gộp (debounce) nhiều event liên tiếp;
  - event có `truncated: true`, event `reindexed`, hoặc kết nối lại: `refreshTree()` toàn bộ như hiện nay.
- Thao tác của chính người dùng (tạo, đổi tên, xoá, upload) đã phát event `changed` kèm `paths` ngay lập tức (`knowledgeBackend.ts`, các lời gọi `publish`). Bỏ lời gọi `refreshTree()` ngay sau các thao tác đó và dựa vào event này, thay vì viết cập nhật cục bộ riêng cho từng chỗ. Giữ `refreshTree()` ở chỗ đổi space và lần nạp đầu.
- Virtual scrolling cho danh sách node đang hiện (cây đã làm phẳng theo trạng thái mở/đóng). `package.json` chưa có thư viện nào cho việc này: tự viết phiên bản tối thiểu với chiều cao hàng cố định, trong một component hoặc composable riêng.
- Giữ nguyên hành vi chọn, mở rộng, kéo file và thả vào thư mục hiện có (`startDraggingVaultFile`, `onFolderDragOver`).

## Tiêu chí xong

- [x] Test đơn vị cho hàm áp dụng danh sách path vào cây: thêm file vào thư mục chưa có, xoá file cuối cùng của thư mục, đổi tên (hai path from/to).
- [x] Browser E2E với fixture API mock 5.000 file: sửa/lưu một trang không gọi lại endpoint cây, cuộn tới file cuối với DOM dưới 80 row, trạng thái mở được giữ.
- [x] `scripts/agent-test.sh web test` và `scripts/agent-test.sh web typecheck` PASS.

## Comments

- `web test`: PASS, 135 files / 861 tests. `web typecheck`: PASS. Targeted Knowledge E2E: PASS.
- E2E 5.000 file dùng fixture và API mock; nó xác nhận virtual window, scroll tới node cuối, trạng thái folder và số lần gọi `/tree` sau khi save. Chưa xác minh bằng vault/backend thật.
- Review follow-up: external non-Markdown events now refresh the physical tree because the poller reports files of every extension and the read endpoints only support Markdown. Markdown paths remain incremental; unit regression covers `.PNG`, `.md`, and local folder events.
- Full `web e2e`: 14 passed, 15 failed ở các assertion telemetry `system-navigation` `data-live`, ngoài ticket này.
- Review follow-up: the HTTP Admin backend now publishes `changed` with the touched paths after every write, move, delete, import, ingest, publish and folder creation, and `reindexed` after a rebuild, as the memory backend does; non-Markdown paths other than a new folder set `truncated: true`. Events with more than 50 paths reload the tree instead of reading every file. `web test` (863) and the Knowledge E2E (2) PASS.
