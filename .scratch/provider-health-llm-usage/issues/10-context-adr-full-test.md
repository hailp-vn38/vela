# 10: CONTEXT.md, ADR 0151/0152, test toàn bộ

**What to build:** Ghi quyết định thành ADR, thêm thuật ngữ vào CONTEXT.md, chạy test toàn bộ.

**Blocked by:** 02, 06, 08, 09

Status: ready-for-agent

Spec: [provider-health-llm-usage](../spec.md)

- [ ] `docs/adr/0151-in-memory-provider-health-and-usage-based-probe-schedule.md`:
  - health chỉ trong RAM;
  - health là quan sát, không phải admission;
  - probe không tốn token;
  - lịch theo đang dùng / không dùng;
  - phân loại lỗi;
  - gộp vào System Live.
  Kiểm số ADR còn trống lúc làm.
- [ ] `docs/adr/0152-llm-usage-ledger-hourly-aggregates.md`:
  - `LlmEvent::Usage`;
  - decorator tại seam materialize;
  - bucket theo giờ trong RAM, flush 30s;
  - usage vắng nghĩa là không biết;
  - không FK;
  - retention 180 ngày.
  Tham chiếu ADR 0102, 0064.
- [ ] `CONTEXT.md` thêm **Provider Health**, **Health Probe**, **LLM Usage Ledger**, kèm `_Avoid_`, theo §9 của tài liệu thiết kế.
- [ ] Cập nhật [docs/provider-health-and-llm-usage-design.md](../../../docs/provider-health-and-llm-usage-design.md): Status → Implemented, link ADR, ghi các điểm lệch so với thiết kế.
- [ ] `scripts/agent-test.sh full` qua. Chạy thêm với `--features qualification-providers`.

## Comments
