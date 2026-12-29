# Đo hiệu năng TTS Bambu Breeze (`bambu_onnx`)

Đo ngày 2026-12-17 trên Apple M1 Pro (8 nhân: 6 hiệu năng cao, 2 tiết kiệm điện), ONNX Runtime 1.24.4 trên CPU, build release, giọng `vi_nu2_bac`, tốc độ 100%. Commit gốc: `ca37412f`.

Bộ đo: một chương trình tạm (không commit) mở worker qua `ConfiguredBambu`, warmup, rồi chạy mỗi câu 3–5 lần và lấy trung vị. TTFA là thời gian tới chunk PCM đầu tiên. RTF bằng thời gian xử lý chia cho độ dài audio (nhỏ hơn là nhanh hơn).

| Câu | Nội dung |
| --- | --- |
| short | "Dạ, em đây ạ." |
| medium | Hai câu, 6 s audio |
| long | Bốn câu, 18 s audio; câu đầu dài 144 token |

## Thời gian theo giai đoạn

Synth chiếm khoảng 95% thời gian mỗi câu. PL-BERT mất 12–60 ms, frontend (chuẩn hoá, G2P, map token) 1–5 ms.

Profiling ORT trên graph synth, theo loại op: `Conv` 68%, `Sin` 14%, `ConvTranspose` 5%, `LSTM` 2%. Phần tốn là vocoder sinh sóng âm.

Mỗi câu, graph sinh thêm khoảng 1 s im lặng mà `trim_padding` cắt bỏ. Token biên `0` ở đầu luôn được dự đoán khoảng 32 khung × 25 ms ≈ 800 ms.

## Số luồng

Mỗi worker dùng pool luồng riêng (per-session, `[runtime.onnx.threads] bambu_onnx`), một request tại một thời điểm:

| Luồng | short TTFA | medium TTFA / RTF | long RTF |
| --- | --- | --- | --- |
| 2 | 796 ms | 1353 ms / 0.50 | 0.46 |
| 4 (mặc định) | 467 ms | 785 ms / 0.29 | 0.26 |
| 6 | 382 ms | 635 ms / 0.24 | 0.22 |
| 8 | 641 ms | 931 ms / 0.32 | 0.27 |

8 luồng chậm hơn 6 vì phần việc rơi sang nhân tiết kiệm điện.

Hai request đồng thời (`tts_concurrency = 2`), RTF câu medium:

| Cấu hình | 1 request | 2 request đồng thời |
| --- | --- | --- |
| Per-session 6 luồng | 0.24 | 0.55 |
| Per-session 4 luồng | 0.29 | 0.45 |
| Per-session 3 luồng | — | 0.38 |
| `shared_pool_threads = 6` | 0.25 | 0.36 |

Tổng số luồng vượt số nhân hiệu năng cao thì các worker tranh CPU của nhau. Pool dùng chung 6 luồng giữ được tốc độ của 6 luồng khi chỉ có một request, và chia đều khi có hai.

Khuyến nghị: trên host cần nhiều session nói cùng lúc, đặt `shared_pool_threads` bằng số nhân hiệu năng cao. Nếu không, đặt `bambu_onnx` bằng số nhân đó chia cho `tts_concurrency`. Cần đo lại trên host triển khai.

## Hướng đã thử và không dùng

- **CoreML execution provider.** RTF 0.24–0.25, chậm hơn CPU 6 luồng; mở session mất 1.3–8.4 s; định dạng MLProgram lỗi vì graph có shape động rỗng.
- **Lượng tử hoá int8.** PL-BERT chỉ chiếm vài phần trăm thời gian. Kernel `ConvInteger` của lượng tử hoá động không tối ưu trên CPU; int8 tĩnh cho vocoder thường làm giảm chất lượng tiếng.
- **Giới hạn thời lượng token biên đầu trong graph** (4 hoặc 12 khung). Nhanh hơn 1.09–1.27×, nhưng phổ audio lệch bản gốc 3–6 lần mức nhiễu giữa hai lần chạy, tức là đã đổi cách đọc đầu câu. Muốn dùng phải nghe thử và sửa file ONNX tải về.
- **Bớt copy tensor trong `infer`.** Dưới 1 ms mỗi câu, không đáng kể so với synth.
- **Tách chunk đầu ở frontend.** `SpeechOutput` đã cắt câu trả lời của LLM thành đoạn tối đa 160 ký tự (`[speech_output]`), nên trong voice chat chunk đầu không dài hơn mức đó.
