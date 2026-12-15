# 09: Gỡ adapter `llm_gateway` cũ và cập nhật tài liệu

Status: ready-for-agent

**What to build:** Bỏ adapter `llm_gateway` khỏi registry, bỏ `gateway_binding` ở mọi nơi trong `vela-server`, xoá các dòng provider cũ đã tắt ở issue 08, và cập nhật tài liệu.

Xem spec: [Mục tiêu](../spec.md#mục-tiêu), [Tài liệu cần sửa](../spec.md#tài-liệu-cần-sửa). Invariant G6.

**Blocked by:** 07, 08

## Chi tiết

- Xoá: `providers/llm/gateway/{config.rs, descriptor.rs}`, `provider/{mod.rs, late_bound.rs}` (phần HTTP), `LlmGatewayConfig`, `delegates_credentials_to_gateway`, trường `gateway_binding` trong `OpenAiConfig`, `ResolvedLlmProvider.gateway_binding`, `llm_config_tags` phần Muse.
- Phần còn lại của `providers/llm/gateway` chỉ là Muse. Đổi tên module thành `providers/llm/muse`.
- Bỏ `pub use` chuyển tiếp ở `services::llm_gateway`. Sửa đường dẫn `use` sang `llm_gateway::…`.
- Một migration, theo đúng thứ tự: dựng lại `inference_api_aliases` (bỏ `provider_id` và FK `ON DELETE CASCADE`, đặt `model_ref NOT NULL`), rồi mới xoá các dòng provider đã tắt ở issue 08.
- Parse file config gặp adapter `llm_gateway` hoặc trường `gateway_binding` thì dừng khởi động, với lỗi nêu tên instance và bảo dùng model trong `llm_gateway_models`.
- Tài liệu: ADR mới; `docs/vela-server-build-split-assessment.md` (mục 6, mục 7, "Cách đo lại"); `GLOSSARY.md`; `AGENTS.md` mục "Library crates".
- Đo lại thời gian build, ghi vào tài liệu đánh giá.

## Acceptance

- [ ] `rg "gateway_binding|LlmGatewayConfig|ADAPTER_NAME: &str = \"llm_gateway\"" crates/vela-server/src` không còn kết quả (trừ migration).
- [ ] Alias của Inference API còn nguyên sau khi xoá dòng provider cũ.
- [ ] File config còn instance `llm_gateway` thì khởi động báo lỗi nêu tên instance.
- [ ] `scripts/agent-test.sh full` và `web test` pass.
- [ ] Số đo build mới có trong tài liệu đánh giá.

## Comments
