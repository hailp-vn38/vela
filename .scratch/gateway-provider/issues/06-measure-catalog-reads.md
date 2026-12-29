# 06: Đo số lần đọc catalog mỗi call; chỉ thêm snapshot khi cần

Status: resolved
Spec: ../spec.md (user story 33)
Thiết kế: docs/adr/0185-llm-gateway-limits-and-usage.md, bước 8

Ưu tiên thấp. Không chặn ticket nào.

## Phạm vi

- Đo thời gian `GatewayModels::served` trên hot path của Voice (và `CatalogCache::models` của Inference API) với SQLite thật. Ghi số đo (máy, số row, thời gian) vào mục mới cuối `docs/adr/0185-llm-gateway-limits-and-usage.md`.
- Nếu không đáng kể so với thời gian tới token đầu tiên: dừng, ghi kết luận, đặt `Status: resolved`.
- Nếu đáng kể:
  - Snapshot catalog trong RAM ở `LlmGatewayHub` hoặc `GatewayLeases`, invalidate khi admin ghi row. Không đặt ở `GatewayModels`.
  - `CatalogCache` của Inference API dùng lại snapshot.
  - Thêm một câu vào doc của `crates/llm-gateway/src/lib.rs` nói catalog đọc từ đâu.
  - Model bị tắt giữa hai lần đọc trả `404` thay vì `503` nếu snapshot cho phép.

## Test

- Nếu thêm snapshot: admin tắt row thì call kế tiếp bị `Refused`; sửa row thì call kế tiếp dùng giá trị mới.

```bash
scripts/agent-test.sh package llm-gateway
scripts/agent-test.sh targeted inference_api vela-server
```

## Tiêu chí xong

- [ ] Có số đo trong tài liệu và kết luận làm hay không.

## Comments
