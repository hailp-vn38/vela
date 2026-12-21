# ADR 0156 — Gateway Call sở hữu refresh và failover

Status: Proposed, 2026-11-19.
Amends: [ADR 0130](0130-internal-llm-gateway-oauth-account-pools.md), về nơi đặt chính sách refresh khi `401`, failover trong pool và trạng thái runtime của Gateway Account. Ngoại lệ retry của ADR-0130 trong [ADR 0023](0023-zero-provider-retries.md) giữ nguyên giới hạn, chỉ đổi nơi thực thi.
Keeps: [ADR 0062](0062-credential-free-typed-provider-config.md), [ADR 0134](0134-resumable-tool-operations-and-job-muse-sessions.md), [ADR 0137](0137-subagent-owned-muse-task-sessions.md), [ADR 0151](0151-in-memory-provider-health-and-usage-based-probe-schedule.md).
Design: [llm-gateway-call-redesign](../llm-gateway-call-redesign.md). Spec: [llm-gateway-call](../../.scratch/llm-gateway-call/spec.md).

## Context

ADR-0130 đặt refresh khi `401` và failover trong pool ở `LlmGatewayProvider`, dựa trên các method của `LlmGatewayHub` (`acquire_lease`, `try_refresh_on_unauthorized`, `report_outcome`) với thứ tự gọi bắt buộc. Mỗi luồng (chat, vision, Muse chat, Muse media, Muse task) tự viết lại vòng lặp, và các bản đã lệch nhau: vision đổi mọi lỗi thành `Rejected`, Muse failover có thể chọn lại đúng account vừa lỗi, Muse task không phân loại lỗi lease. Trạng thái quan sát được từ upstream (cooldown, đã bị `401`) nằm chung với bản ghi DB, nên một lần reload có thể đưa account vừa bị `401` trở lại `Active`. Provider lấy hub qua global `SharedGatewayHub`, với ràng buộc thứ tự khởi tạo không được ghi ở đâu.

## Decision

1. **Gateway Call là Module duy nhất sở hữu chính sách.** `GatewayLeases::run(binding, attempt)` thực hiện lấy lease, refresh single-flight khi `401`, báo kết quả và failover. Caller chỉ phân loại lỗi của Gateway Attempt và cho biết nó có phải Committed Attempt hay không. `acquire_lease`, `try_refresh_on_unauthorized` và `report_outcome` không còn thuộc interface.
2. **Giới hạn giữ nguyên như ADR-0130**: tối đa `MAX_POOL_FAILOVER_ATTEMPTS` Gateway Attempt cho `pool:<vendor>`, 1 cho `account:<key>`; mỗi account refresh tối đa một lần trong một Gateway Call; Committed Attempt không bao giờ được gửi lại hay failover.
3. **Failover chỉ chuyển sang account khác** account vừa thử. Khi dừng, Gateway Call trả lỗi đã phân loại của Gateway Attempt cuối, không đổi thành `Rejected`.
4. **Account Health tách khỏi bản ghi Gateway Account.** Reload bản ghi không xoá Account Health. Trạng thái "đã bị từ chối xác thực" chỉ hết khi credential đổi, refresh thành công, hoặc Admin thao tác.
5. **Data plane tách khỏi control plane.** Provider chỉ phụ thuộc `GatewayLeases` (`run`, `probe`, `vendor_of`, `replace_records`). OAuth login, CRUD, quota và proactive refresh ở lại `LlmGatewayHub`, dùng chung khoá single-flight. `run_pinned` và `pin` (cùng `acquire_account_for_polling` và `LeaseMode::Polling`) đã bị xoá: chúng chỉ phục vụ Job Session của Muse, mà [ADR 0170](0170-remove-muse.md) đã gỡ. Dựng lại sau này cần thêm lại `pin` và `LeaseMode::Polling` (bỏ qua cooldown).
6. **Mỗi vendor HTTP là một `WireAdapter`** và tự phân loại HTTP status. Muse là provider riêng, được chọn một lần theo vendor của binding. Binding `account:<key>` chưa biết vendor lúc build dùng provider late-bound: nó dựng provider thật ở lần đầu biết vendor, và tới lúc đó trả `Rejected`. Build không bao giờ lỗi vì account chưa có.
7. **Gateway được truyền vào lúc build provider** qua `ProviderBuildContext`. `SharedGatewayHub` bị xoá.

## Considered Options

- **Giữ vòng lặp ở provider, chỉ gom thành helper dùng chung**: rẻ hơn, nhưng thứ tự gọi vẫn thuộc interface của hub, Muse task và các caller mới vẫn có thể gọi thẳng `acquire_lease` rồi lệch tiếp.
- **Đưa refresh và failover xuống middleware HTTP (`reqwest`)**: Muse không đi qua HTTP request/response đơn giản (WebSocket, VM, CDP), nên vẫn cần vòng lặp thứ hai.
- **Ghi trạng thái `401` xuống DB ngay khi quan sát**: bền qua restart, nhưng thêm SQL vào đường báo kết quả và trộn quyết định của Admin với quan sát runtime. Account Health trong RAM đủ cho mục tiêu, vì proactive refresh sau restart sẽ phát hiện lại.
- **Giữ một provider có nhánh Muse**: tránh vấn đề vendor chưa biết lúc build, nhưng giữ lại các check `starts_with("muse-")` đang mâu thuẫn nhau.
- **Trả lỗi build khi account của binding chưa có**: lúc boot, provider được build trước khi hub nạp snapshot, nên mọi binding `account:<key>` sẽ lỗi; lỗi build provider bắt buộc chặn server khởi động; thêm account không build lại provider.

## Consequences

- Năm thay đổi hành vi có chủ đích, liệt kê ở mục 10 của tài liệu thiết kế. Mọi hành vi khác giữ nguyên.
- `LlmFactory::build` đổi signature; 4 impl phải sửa.
- Account bị xoá rồi tạo lại cùng key với vendor khác sẽ bị `Rejected` trên provider đã bind, cho tới khi provider được reload.
- Một account bị `401` sẽ cần Admin can thiệp hoặc credential mới, kể cả khi bảng `llm_gateway_accounts` được reload vì lý do khác.
