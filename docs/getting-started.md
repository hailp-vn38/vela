# Getting started

Mục tiêu: từ repo trống đến một Voice Session chạy được, kèm Studio. Thời gian khoảng 15 phút, chưa tính lần tải model đầu tiên.

## 1. Yêu cầu

- Rust theo [`rust-toolchain.toml`](../rust-toolchain.toml), C/C++ toolchain, CMake, pkg-config. Libopus được bundle.
- ONNX Runtime dynamic library nếu dùng provider ONNX local (macOS `.dylib`, Linux `.so`).
- Node.js 22.12+ và npm để chạy Studio.
- Credential cho provider remote bạn chọn (LLM, và TTS nếu remote).
- Tùy chọn: Python 3, `espeak-ng`, `ffmpeg` để tạo audio enrollment.

## 2. Cấu hình tối thiểu

```bash
cp config.example.toml config.toml
```

Sửa `config.toml`:

1. `[runtime.onnx].library`: đường dẫn tới ONNX Runtime của máy bạn.
2. `[api]`: `enabled = true` và `jwt_secret` ngẫu nhiên từ 32 ký tự (`openssl rand -hex 32`).
3. (Tùy chọn) `[auth].token`: bearer token cho client voice. Rỗng nghĩa là không kiểm bearer.

File config không khai báo provider. Sau khi server chạy, vào Studio: tải model cho adapter local ở trang Models, tạo provider VAD, ASR, LLM, TTS ở trang Providers, rồi chọn provider mặc định cho từng loại ở mục *Server default providers* ([providers](guides/providers.md)).

Tham chiếu từng khóa: [configuration.md](reference/configuration.md). Nếu chỉ muốn thử voice, không cần bật gì thêm. Muốn dùng Jobs, Wiki, Memory… thì bật ở **Hệ thống → Cài đặt hệ thống**; tác vụ nền dùng LLM mặc định của server, hoặc LLM chọn ở Jobs → Settings.

Lưu token từ Studio cần khóa mã hóa credential. Tạo file khóa và trỏ tới nó:

```bash
openssl rand -base64 32
```

```json
{ "current_version": 1, "keys": { "1": "<kết quả lệnh trên>" } }
```

Đặt vào `[deployment].credential_keys_file`. Giữ file khóa riêng khỏi SQLite và khỏi git.

## 3. Chạy server

```bash
VELA_CONFIG=config.toml cargo run --locked -p vela-server --bin vela-server
```

Lần đầu server tải model của mọi provider local khai báo vào `models/` nên có thể lâu. Kiểm tra:

```bash
curl --fail http://127.0.0.1:8000/ready
```

`/health` là liveness, `/ready` còn kiểm tra SQLite. SQLite nằm ở `data/vela.db`, server tự tạo thư mục và migration.

## 4. Chạy Studio

```bash
cd apps/admin-web
cp .env.example .env
npm ci
npm run dev
```

Mở `http://127.0.0.1:5173`, đăng nhập bằng Admin Password mặc định `admin` và đổi ngay theo yêu cầu.

## 5. Tạo Agent và Device

Database trống không có Agent hay Device; khi enrollment tắt, Device chưa đăng ký bị từ chối (HTTP 403).

1. Trong Studio tạo **Agent** (enabled), tùy chọn gắn **Template** và provider bindings; slot chưa bind dùng provider mặc định của server (trang Providers).
2. Thêm **Device** với Device ID đúng bằng giá trị client gửi trong header `Device-Id`, gán Agent, enabled.

Muốn Device tự đăng ký bằng mã sáu chữ số, bật enrollment (xem [Device enrollment trong README](../README.md#device-enrollment) và [ADR 0074](adr/0074-websocket-enrollment-session.md)).

## 6. Thử một cuộc hội thoại

**Cách nhanh nhất, không cần thiết bị:** vào System → Assistant trong Studio, chọn Agent/Template và bật Virtual Device, cấp quyền micro rồi nói. Truy cập từ máy khác cần HTTPS để trình duyệt cho phép micro. Xem [Studio Assistant](api/studio-assistant.md).

**Với client của bạn:** kết nối `ws://127.0.0.1:8000/voice/v1/` kèm header `Protocol-Version: 1`, `Device-Id`, `Client-Id` (và `Authorization: Bearer <auth.token>` nếu có), rồi làm theo [đặc tả WebSocket V1](reference/websocket-protocol-v1.md). Firmware tham chiếu: [firmware/esp32](../firmware/esp32/README.md).

## 7. Kiểm tra và chạy test

Mọi test chạy qua wrapper, từ thư mục gốc:

```bash
scripts/agent-test.sh check
scripts/agent-test.sh targeted <bộ-lọc>
scripts/agent-test.sh web test
```

Xem [chiến lược test](testing/00-test-strategy.md).

## 8. Gỡ lỗi nhanh

| Triệu chứng | Kiểm tra |
| --- | --- |
| Server thoát lúc khởi động | Log có tên khóa cấu hình sai; khóa đã gỡ bị từ chối; ONNX library sai đường dẫn; model không tải được; thiếu audio enrollment khi bật enrollment |
| `/ready` trả lỗi | SQLite không mở được (quyền thư mục `data/`), hoặc runtime provider bắt buộc chưa sẵn sàng |
| WS trả 403 | Device chưa tồn tại/enabled, Agent chưa enabled |
| WS trả 401 | `Authorization` sai hoặc thiếu khi `auth.token` được đặt |
| Studio không đăng nhập | `api.enabled` chưa bật hoặc `jwt_secret` ngắn hơn 32 ký tự |
| Trò chuyện không có tiếng | LLM/TTS còn placeholder; xem log của provider; thử trang Provider test trong Studio ([live-testing](api/live-testing.md)) |

## Bước tiếp theo

[Kiến trúc](architecture.md) · [Docker](../README.md#docker) · [Knowledge Wiki](../README.md#knowledge-wiki) · [Mục lục tài liệu](README.md)
