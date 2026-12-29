# 05: Agent route lấy runtime qua `acquire_gateway_until`

Status: wontfix
Spec: ../spec.md (Out of Scope)
Thiết kế: docs/adr/0185-llm-gateway-limits-and-usage.md, bước 7; Q3 (đã quyết định: không làm)

## Lý do không làm

- Admission làm hẹp quota: agent route tranh quota toàn server với `/v1`; với `llm_concurrency = 2`, agent job và `/v1` cộng lại chỉ còn 1 chỗ.
- Lợi ích về mã nguồn gần như bằng 0: `Observers` khoảng 90 dòng, đã dùng chung `metered::classify` với `meter_llm`, và vẫn cần cho Direct route.
- Mất signal mà `meter_llm` không thấy: timeout của watchdog phía agent, `CallFailure::protocol`.
- Mất chi tiết lỗi lưu theo task (`details.store_for_current_task`), trừ khi mở rộng trait `LlmProvider` hoặc để runtime giữ kiểu cụ thể.

Nếu sau này cần admission cho agent route: xin permit `Background` trực tiếp trong `GatewayModelRoute`, giữ nguyên `Observers` và `failure_detail()`. Mở ticket mới khi đó.

## Comments
