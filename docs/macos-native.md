# Chạy production native trên macOS

Mỗi GitHub Release có một gói `vela-<tag>-macos-arm64.tar.gz`. Gói chạy được ngay trong thư mục giải nén: config, secrets, dữ liệu, model và log đều nằm cạnh `vela.sh`. Không cần Docker, không cần cài Rust hay Node.

Linux vẫn dùng image Docker (`scripts/compose.sh`).

## Cài và chạy

1. Tải gói từ trang Releases, kiểm tra checksum, giải nén ở thư mục bất kỳ:

```bash
shasum -a 256 -c vela-v1.0.0-macos-arm64.tar.gz.sha256
```

```bash
tar -xzf vela-v1.0.0-macos-arm64.tar.gz && cd vela-v1.0.0-macos-arm64
```

2. Tạo config và secrets (chỉ tạo file còn thiếu, không ghi đè):

```bash
./vela.sh init
```

3. Sửa `config.toml` (khóa provider, `server.public_ws_url`) và `secrets.env`. Model được provider tự tải vào `models/` khi chưa có.

4. Chạy thử ở foreground (Ctrl-C để dừng):

```bash
./vela.sh run
```

5. Chạy nền và tự khởi động khi đăng nhập:

```bash
./vela.sh service-install
```

Với Mac dùng làm server không ai đăng nhập, dùng `./vela.sh service-install --daemon` (cần `sudo`, chạy từ lúc boot). Đồng thời tắt sleep cho máy.

Trong thư mục sau khi `init`:

```text
vela.sh  VERSION  bin/  web/  runtime/onnxruntime/  assets/  share/   ← từ gói
config.toml  secrets.env  credential-keys.json                       ← của bạn (600)
data/  models/  logs/  runtime/kokoro-vi/                            ← của bạn
```

Backup `config.toml`, `secrets.env`, `credential-keys.json` và `data/`. Mất `credential-keys.json` thì không giải mã được credential đã lưu.

## Web UI

Server chỉ nghe trên `127.0.0.1:8000`. Web UI và proxy chạy bằng nginx của Homebrew:

```bash
brew install nginx
```

```bash
./vela.sh web-config > "$(brew --prefix)/etc/nginx/servers/vela.conf" && brew services restart nginx
```

Mặc định web chạy ở cổng 8080; đổi bằng `VELA_WEB_PORT=... ./vela.sh web-config`. Device Push dùng broker ngoài (HiveMQ Cloud) hoặc `brew services start mosquitto`, xem [device-push-mqtt-setup.md](device-push-mqtt-setup.md).

## Vận hành

| Việc | Lệnh |
|---|---|
| Sửa `config.toml` hoặc `secrets.env` | sửa file, rồi `./vela.sh restart` |
| Trạng thái, health, ready | `./vela.sh status` |
| Log | `./vela.sh logs` (file trong `logs/`) |
| Kiểm tra thư mục | `./vela.sh check` |
| Dừng / chạy lại service | `./vela.sh stop` / `./vela.sh start` |
| Gỡ service (giữ file) | `./vela.sh service-uninstall` |

## Lên phiên bản mới

Giải nén bản mới cạnh bản cũ, chuyển dữ liệu sang, rồi chuyển service:

```bash
cd vela-v1.1.0-macos-arm64 && ./vela.sh import-from ../vela-v1.0.0-macos-arm64
```

```bash
../vela-v1.0.0-macos-arm64/vela.sh service-uninstall && ./vela.sh service-install
```

`import-from` sao chép `config.toml`, `secrets.env`, `credential-keys.json`, `data/`, `models/` và `runtime/kokoro-vi/`. Thư mục cũ giữ nguyên, nên muốn quay lại bản cũ chỉ cần đảo lệnh thứ hai. Lưu ý: dữ liệu ghi ở bản mới sau thời điểm chuyển sẽ không có ở bản cũ.

## Build gói (CI)

`.github/workflows/release.yml` chạy khi push tag `v*`:
- Image `vela-server` và `vela-web` cho `linux/amd64` và `linux/arm64`, đẩy lên `ghcr.io/<owner>/`.
- Gói macOS arm64 build trên `macos-14` bằng `scripts/package-macos.sh`. Trước khi upload, CI giải nén gói, chạy `init`, `check`, `run` và gọi `/health`.
- GitHub Release đính kèm gói macOS, file `.sha256` và `SHA256SUMS`.

Build gói trên máy: `scripts/package-macos.sh --version v1.0.0` (ra `dist/`). Nội dung `vela.sh` nằm ở `scripts/macos/vela.sh`.

## Lưu ý

- Gói không ký (codesign). `init` gỡ cờ quarantine của thư mục. Nếu tải bằng trình duyệt và macOS chặn, chạy `xattr -dr com.apple.quarantine <thư mục>` trước `init`.
- Mỗi máy chỉ đăng ký một service (`com.vela.server`, đổi bằng `VELA_LABEL`). `service-install` từ chối nếu service đang trỏ tới thư mục khác.
- Tool media (`ffmpeg`, `yt-dlp`, `deno`) cài bằng `brew install`; service có `PATH` gồm `data/bin` và Homebrew.
