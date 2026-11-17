# ADR 0152 — LLM Usage Ledger theo bucket giờ

Status: Accepted, 2026-11-17.
Related: [ADR 0028](0028-bounded-graceful-shutdown.md) (graceful shutdown), [ADR 0063](0063-forward-only-schema-migrations.md) (migration tiến một chiều), [ADR 0064](0064-sqlite-contention-without-application-retry.md) (SQLite contention), [ADR 0070](0070-conditional-admin-hard-delete.md) (xoá Provider có điều kiện), [ADR 0102](0102-job-llm-activity-database-sql.md) (usage vắng mặt là không biết), [ADR 0130](0130-internal-llm-gateway-oauth-account-pools.md) (LLM Gateway), [ADR 0147](0147-single-provider-adapter-registration.md) (materialization provider).
Spec: [provider-health-llm-usage](../../.scratch/provider-health-llm-usage/spec.md).

## Bối cảnh

LLM wire có thể báo số token thực tế, nhưng ghi SQLite cho từng request sẽ thêm write contention vào hot path của Voice. Usage cũng phải đi cùng Provider, model và nguồn gọi để Admin phân tích, trong khi việc thiếu usage từ một upstream phải phân biệt với usage bằng không.

## Quyết định

- Thêm `LlmEvent::Usage(TokenUsage)`. Adapter phát tối đa một event usage trước `Finished` khi upstream cung cấp số liệu. Không có event nghĩa là usage không biết, không phải 0; counters ghi riêng `usage_unknown`.
- `UsageSource` phân biệt `Voice`, `Job`, `WikiChat`, `Memory`, `Diagnostic` và `Other`. `LlmRequest` mặc định `Other` để call site chưa gán nguồn vẫn hợp lệ.
- `MeteredLlm` triển khai `LlmProvider` và được bọc một lần tại seam materialize của loader legacy, database loader và managed runtime. Decorator ghi usage/failure vào Ledger và báo outcome qua observer health. Các capability methods, `agent_task()` và `durable_media()` được ủy quyền. Muse agent session, embedding, vision và usage theo OAuth account không thuộc v1.
- Gateway task-flow executor sử dụng `LlmGatewayProvider` cụ thể thay vì `dyn LlmProvider`, vì vậy nó thu `Usage` trực tiếp và ghi Ledger. Executor này chỉ chạy Orchestrator Job; WikiChat Admin Ask dùng LLM runtime đã bọc và đặt `UsageSource::WikiChat`.
- `LlmUsageLedger::record` cộng counters đồng bộ vào map trong RAM theo `(provider_key, model, source, hour_start UTC)`. Nó không mở transaction hay await trên hot path. Worker flush mỗi 30 giây và lifecycle thực hiện lần flush cuối trong cùng shutdown grace deadline.
- Flush ghi batch trong transaction SQLite bằng UPSERT cộng dồn. Lỗi SQL hoặc huỷ future khôi phục batch vào RAM. Query đọc phần đã flush cùng pending buffer để UI thấy số liệu gần thời gian thực.
- Migration forward-only tạo `llm_usage_hourly` với khoá `(provider_key, model, source, hour_start)`, `WITHOUT ROWID` và index theo `hour_start`. Bảng không có foreign key tới `providers`, để xoá Provider không bị chặn. Job retention hiện có xoá hàng cũ hơn 180 ngày.
- Chỉ metadata được lưu: không prompt, output, secret hoặc nội dung request. Đây là telemetry, không phải dữ liệu billing; crash có thể làm mất phần chưa flush.

## Lựa chọn bị loại

- Ghi mỗi request vào `job_events` hoặc bảng per-request: bị loại vì tạo SQLite write trên hot path và trùng lặp lifecycle metadata (ADR 0064, ADR 0102).
- Ghi DB trực tiếp từ wire hoặc từng call site: bị loại vì tăng coupling và dễ bỏ sót call path; decorator giữ một seam materialize, ngoại lệ gateway executor có test riêng.
- FK tới bảng Provider: bị loại vì Provider có thể bị xoá sau khi số liệu đã được ghi (ADR 0070).
- Diễn giải usage thiếu thành 0: bị loại vì không thể phân biệt provider không báo số liệu với provider thực sự báo 0 (ADR 0102).

## Hệ quả

- Lưu trữ theo giờ giảm write volume và tránh await DB trong `record`, đổi lại số liệu chưa flush nằm trong RAM và có thể mất khi process dừng bất thường.
- Query có thể tổng hợp cả phần đã flush lẫn buffer chưa flush. `requests`, `failed_requests`, `usage_unknown` và token counts là số liệu vận hành, không phải hoá đơn.
- `provider_id` là metadata tuỳ chọn; `provider_key` ổn định theo Provider Reference và usage vẫn truy vấn được sau khi Provider bị xoá.
- Test SQLite in-memory xác minh cộng dồn UPSERT, UTC bucket, pending query, flush lỗi/cancellation, shutdown flush và retention.
