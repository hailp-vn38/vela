# ADR 0182 — Worker, giới hạn đồng thời và thứ tự ưu tiên của Voice

Status: Chấp nhận, đang áp dụng.
Gom từ: 0009, 0017, 0023, 0040, 0041, 0042, 0096, 0154, 0155.

## Bối cảnh

Model local giữ state theo luồng và không hủy được ngay. Voice cần phản hồi nhanh, còn agent nền dùng chung provider với nó.

## Quyết định

### Ranh giới

1. `providers` chỉ biết provider. `workers` sở hữu session thay đổi được của provider, slot, timeout và quarantine. `session` sở hữu lượt và Generation.
2. ASR và VAD dùng chung lõi `SlotRuntime`. `WorkerSupervisor` là nơi duy nhất nhận event của worker và chuyển vào mailbox đúng session.
3. Một luồng ASR gắn với một worker từ lúc mở tới lúc kết thúc hoặc hủy. VAD gắn với cả chu kỳ Auto và chỉ nghe lại sau `ResetDone`. Manual không dùng VAD.
4. Slot chỉ được trả sau khi worker xác nhận đã dọn xong. Quá hạn thì slot bị quarantine và session liên quan đóng; server vẫn chạy.

### Giới hạn

5. Mọi hàng đợi đều có giới hạn. Mặc định hiện tại:

   | Giới hạn | Mặc định |
   | --- | --- |
   | `limits.max_active_turns` | 8 |
   | `limits.llm_concurrency`, `limits.tts_concurrency` | 2 |
   | `workers.vad.max_workers` | 4 |
   | `workers.asr.max_workers` | 2 |
   | `limits.voice_admission_wait_ms` | 1.000 |

6. Active Turn permit được xin khi câu nói kết thúc và giữ tới khi lượt đóng. Nó tách khỏi lease của luồng ASR. Hết permit thì bỏ lượt, không xếp hàng.
7. LLM và đoạn TTS đầu tiên của Voice được chờ capacity tối đa `voice_admission_wait_ms`; `0` là từ chối ngay. ASR và VAD không chờ, vì audio đang nói không giữ lại được.
8. Khi Voice đang chờ một quota, Diagnostic và Background trên quota đó bị từ chối ngay. Background không bao giờ được chiếm chỗ dành cho Voice.
9. TTS giữ permit cho cả stream; các đoạn sau không xin lại.

### Retry

10. Không tự gọi lại một thao tác ASR, LLM, TTS hay `tools/call`. Ngoại lệ duy nhất là LLM Gateway, trước khi phát dữ liệu ra ngoài ([ADR 0185](0185-llm-gateway-limits-and-usage.md)). Task nền có cơ chế thử lại riêng ([ADR 0194](0194-background-tasks-orchestrator.md)).

## Lựa chọn đã loại

- Chờ không giới hạn: người dùng nghe như hệ thống treo.
- Pool job chung cho mọi loại worker: chuyển frame giữa worker làm hỏng state của luồng.

## Hệ quả

- Không có giới hạn riêng cho số kết nối WebSocket thoại; số lượt và số worker mới là mức chặn thật.
- Pool chỉ một worker thì Voice luôn thắng và Background có thể không chạy được.
