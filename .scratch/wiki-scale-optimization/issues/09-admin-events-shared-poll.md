# 09: `/knowledge/events` dùng một vòng kiểm tra chung

Status: resolved
Spec: ../spec.md (user story 6)
Thiết kế: .scratch/wiki-scale-optimization/design.md#giai-đoạn-3-đọc-và-hiển-thị-chỉ-admin

## Mục tiêu

Hiện mỗi kết nối SSE cứ 1 giây lại `stat` toàn bộ `wiki/`, `sources/` và file index ([events.rs](../../../crates/vela-server/src/app/admin/knowledge/events.rs)). Thay bằng một vòng kiểm tra chung cho mọi kết nối: N tab mở thì vẫn chỉ một lần `stat` mỗi giây.

## Phạm vi

- Giữ cách phát hiện hiện tại (`snapshot` rồi `changed_paths`), nhưng chạy trong một task chung, khởi tạo một lần trong `AppState` khi có kết nối đầu tiên, phát `knowledge_changed` qua `tokio::sync::broadcast`. Thay đổi chỉ ở index DB (ví dụ sau `embed_pending`) đi cùng vòng này như hiện nay.
- Không dùng crate `notify`: không thêm dependency, và không vướng khác biệt về event file giữa macOS, Linux và bind mount trong Docker. Nếu sau này `stat` toàn vault mỗi giây vẫn tốn rõ, mở ticket mới.
- Task chung dừng khi không còn kết nối nào (hoặc khi `stopping` bị huỷ), và được khởi tạo lại ở kết nối kế tiếp.
- Giữ nguyên định dạng event và hành vi hiện có: `SETTLE_DELAY` gom các thay đổi, `MAX_PATHS` và `truncated`, keep-alive 15 giây, bỏ qua file ẩn, không báo path của file index.
- Giữ event `ready` và `sync_status`. Kết nối mới subscribe broadcast **trước** khi gửi `ready`, để mọi thay đổi sau `ready` đều tới (thay cho việc chụp mốc riêng của từng kết nối).
- Kết nối bị tụt lại sau broadcast (`Lagged`): gửi một event `knowledge_changed` với `paths: []`, `truncated: true` để client nạp lại.

## Tiêu chí xong

- [x] Test: hai kết nối cùng nhận một event khi một file trong `wiki/` đổi.
- [x] Test: ghi nhiều file liên tiếp trong khoảng settle → một event chứa đủ path.
- [x] Test: hơn `MAX_PATHS` path → `truncated: true`.
- [x] Test: kết nối mở sau một thay đổi không nhận lại thay đổi đó, nhưng nhận thay đổi xảy ra sau `ready`.
- [x] Không còn vòng poll theo từng kết nối.
- [x] `scripts/agent-test.sh` cho `vela-server` PASS.

## Comments

- Targeted Knowledge event regressions passed: 6 passed, 0 failed. The isolated `transcript_archive::admin_api::the_archive_stays_readable_and_prunable_while_capture_is_off` retry passed: 1 passed, 0 failed.
- The default `scripts/agent-test.sh package vela-server` run failed in that unrelated `transcript_archive` test with SQLite `table topics already exists`. The integrated package gate remains pending a serialized full package run after the other server ticket is integrated.
- Serialized full package attempt completed 1,451/1,465 library tests (14 ignored), plus earlier integration groups including the Knowledge event tests, with no failures. It was stopped at `config_audio::application_rejects_missing_local_model_artifacts_before_binding` after it opened HTTPS connections and downloaded `local_frame_decode.onnx.part`; this real-model gate is opt-in per `docs/testing/00-test-strategy.md`. The partial model and test SQLite files were removed. Full package acceptance remains unverified.
- Review follow-up: an event with no paths and `truncated: false` means only the index changed; the UI refreshes graph and health without reloading the tree. A client resync sends `truncated: true`. `concurrent_sync_post_returns_conflict` now claims the sync slot directly, since Git sync holds the write gate only while merging; targeted `admin::knowledge` (56) PASS.

- 2026-12-16: `scripts/agent-test.sh run -- cargo test --quiet -p vela-server -- --skip application_rejects_missing_local_model_artifacts_before_binding` PASS (exit 0, 618 s), trên nhánh có thêm ticket 12 và ghi index theo lô. Test bị bỏ tải model TTS thật qua HTTPS, là gate opt-in theo `docs/testing/00-test-strategy.md`. Đóng ticket.
