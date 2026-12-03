# Chạy production native (macOS và Linux)

Mỗi GitHub Release có ba gói, mỗi gói chạy được ngay trong thư mục giải nén: config, secrets, dữ liệu, model và log đều nằm cạnh `vela.sh`. Không cần Docker, không cần cài Rust hay Node.

| Gói | Máy |
|---|---|
| `vela-<tag>-macos-arm64.tar.gz` | Mac Apple Silicon |
| `vela-<tag>-linux-x86_64.tar.gz` | Linux x86_64 (glibc 2.35 trở lên: Ubuntu 22.04+, Debian 12+) |
| `vela-<tag>-linux-aarch64.tar.gz` | Linux ARM64 (cùng yêu cầu glibc) |

Ngoài ra Release đẩy image Docker `vela-server` và `vela-web` lên `ghcr.io/<owner>/` cho `linux/amd64` và `linux/arm64`; cách chạy bằng Docker nằm ở `scripts/compose.sh`.

Yêu cầu trên máy: `bash`, `curl`, `python3` (có sẵn trên macOS và hầu hết bản Linux). Chạy nền cần `launchd` (macOS) hoặc `systemd` (Linux).

## Cài và chạy

1. Tải gói từ trang Releases, kiểm tra checksum, giải nén ở thư mục bất kỳ (ví dụ cho macOS arm64; macOS dùng `shasum -a 256 -c`, Linux dùng `sha256sum -c`):

```bash
shasum -a 256 -c vela-v0.1.0-macos-arm64.tar.gz.sha256
```

```bash
tar -xzf vela-v0.1.0-macos-arm64.tar.gz && cd vela-v0.1.0-macos-arm64
```

2. Tạo config và secrets (chỉ tạo file còn thiếu, không ghi đè):

```bash
./vela.sh init
```

3. Sửa `config.toml` (khóa provider, `server.public_ws_url`) và `secrets.env`. Model được provider tự tải vào `models/` khi chưa có.

4. Chạy thử ở foreground, chạy luôn cả web UI và in địa chỉ web và server (Ctrl-C để dừng):

```bash
./vela.sh run
```

5. Chạy nền và tự khởi động khi đăng nhập:

```bash
./vela.sh service-install
```

Server dùng chung một lệnh cho cả hai hệ điều hành: macOS tạo LaunchAgent, Linux tạo systemd user service (script bật `loginctl enable-linger` để service vẫn chạy khi đã logout và tự lên sau khi boot; nếu không bật được, script in lệnh `sudo` cần chạy). Với máy chủ không ai đăng nhập, dùng `./vela.sh service-install --daemon`: service hệ thống, cần `sudo`, chạy từ lúc boot dưới user hiện tại. Trên Mac nên tắt sleep.

Trong thư mục sau khi `init`:

```text
vela.sh  VERSION  bin/  web/  runtime/onnxruntime/  assets/  share/   ← từ gói
config.toml  secrets.env  credential-keys.json                       ← của bạn (600)
data/  models/  logs/  runtime/kokoro-vi/                            ← của bạn
```

Backup `config.toml`, `secrets.env`, `credential-keys.json` và `data/`. Mất `credential-keys.json` thì không giải mã được credential đã lưu.

## Web UI

`./vela.sh run` (và service do `service-install` tạo) chạy luôn cả giao diện web, không cần cài gì thêm. Lúc khởi động, lệnh in địa chỉ:

```text
Vela v0.1.1
  Web UI     http://127.0.0.1:8080
  Server     http://127.0.0.1:8000  (API, health and ready; opens after provider models are ready)
  Voice WS   ws://127.0.0.1:8080/voice/v1/  (public_ws_url in config.toml, used by devices)
```

- **Web UI** (cổng 8080): phục vụ giao diện và chuyển tiếp `/api`, `/voice`, `/mcp`, `/health`, `/ready` sang server. Thiết bị kết nối voice qua địa chỉ này, nên `server.public_ws_url` trong `config.toml` phải trỏ vào đây.
- **Server** (cổng 8000): chỉ nghe trên `127.0.0.1`, mở sau khi mọi model đã tải xong. Trong lúc đó web vẫn mở, nhưng API trả `502` kèm giải thích. Khi server sẵn sàng, `run` in thêm dòng `Server is up`.

Chỉnh bằng biến môi trường (đặt trong `secrets.env` để service cũng dùng):

| Biến | Mặc định | Ý nghĩa |
|---|---|---|
| `VELA_WEB_PORT` | `8080` | Cổng web |
| `VELA_WEB_BIND` | `127.0.0.1` | Đặt `0.0.0.0` để máy khác trong mạng truy cập (thiết bị voice cần như vậy); khi đó `run` in thêm địa chỉ LAN |
| `VELA_WEB` | `1` | Đặt `0` để chỉ chạy server |

Web UI dùng Python 3 có sẵn trong gói (`share/web-proxy.py`), chưa hỗ trợ HTTPS. Nếu cần TLS hoặc tải cao, chạy nginx thay thế: đặt `VELA_WEB=0` rồi dùng `./vela.sh web-config`.

macOS:

```bash
brew install nginx
```

```bash
./vela.sh web-config > "$(brew --prefix)/etc/nginx/servers/vela.conf" && brew services restart nginx
```

Linux (Debian/Ubuntu):

```bash
sudo apt-get install -y nginx
```

```bash
./vela.sh web-config | sudo tee /etc/nginx/conf.d/vela.conf >/dev/null && sudo nginx -t && sudo systemctl reload nginx
```

Trên Linux, nginx chạy bằng user `www-data` nên phải đọc được thư mục `web/`: đặt gói ở nơi như `/opt/vela` thay vì thư mục home. Device Push dùng broker ngoài (HiveMQ Cloud) hoặc Mosquitto cài tại máy (proxy chuyển `/mqtt-ws` tới `127.0.0.1:9001`, đổi bằng `VELA_MQTT_WS_PORT`), xem [device-push-mqtt-setup.md](device-push-mqtt-setup.md).

## Vận hành

| Việc | Lệnh |
|---|---|
| Sửa `config.toml` hoặc `secrets.env` | sửa file, rồi `./vela.sh restart` |
| Trạng thái, health, ready, web | `./vela.sh status` |
| Log | `./vela.sh logs` (file trong `logs/`) |
| Kiểm tra thư mục | `./vela.sh check` |
| Dừng / chạy lại service | `./vela.sh stop` / `./vela.sh start` |
| Gỡ service (giữ file) | `./vela.sh service-uninstall` |

## Lên phiên bản mới

Giải nén bản mới cạnh bản cũ, chuyển dữ liệu sang, rồi chuyển service:

```bash
cd vela-v0.2.0-macos-arm64 && ./vela.sh import-from ../vela-v0.1.0-macos-arm64
```

```bash
../vela-v0.1.0-macos-arm64/vela.sh service-uninstall && ./vela.sh service-install
```

`import-from` sao chép `config.toml`, `secrets.env`, `credential-keys.json`, `data/`, `models/` và `runtime/kokoro-vi/`. Thư mục cũ giữ nguyên, nên muốn quay lại bản cũ chỉ cần đảo lệnh thứ hai. Lưu ý: dữ liệu ghi ở bản mới sau thời điểm chuyển sẽ không có ở bản cũ.

## Build gói (CI)

`.github/workflows/release.yml` chạy khi push tag `v*`:
- Image Docker server và web, build trên runner cùng kiến trúc rồi gộp thành manifest đa kiến trúc.
- Ba gói native (macOS arm64, Linux x86_64 và aarch64), mỗi gói build trên runner đúng nền tảng bằng `scripts/package-release.sh`. Trước khi upload, CI giải nén gói, chạy `init`, `check`, `run` và gọi `/health`.
- GitHub Release đính kèm các gói, các file `.sha256` và `SHA256SUMS`.

Chạy tay (không tạo Release): vào Actions → release → Run workflow, nhập nhãn phiên bản.

Build gói trên máy: `scripts/package-release.sh --version v0.1.0` (ra `dist/`, theo hệ điều hành và CPU của máy đang build). Nội dung `vela.sh` nằm ở `scripts/release/vela.sh`.

## Browser (obscura)

Module `browser` (crawl render, `fetch_rendered_html`, fallback Muse) chỉ nối tới obscura chạy riêng. Trên máy native hoặc máy dev, chạy mỗi role một container, chỉ publish ra loopback:

```bash
docker compose -f compose.dev-browser.yaml up -d --build
```

Rồi trỏ `config.toml` vào `http://127.0.0.1:9222` (`crawl`), `:9223` (`site_auth`), `:9224` (`trusted`); mẫu có trong `config.example.toml`. Role không cấu hình thì báo `Unavailable`. Container này chặn mạng private, nên không mở được trang phục vụ từ chính máy đó.

Production (`compose.prod.yaml`) chạy `browser-crawl`, `browser-site-auth`, và `browser-muse` khi bật `COMPOSE_PROFILES=muse-browser`. Mỗi role có network CDP `internal` riêng chỉ chung với server; không publish cổng 9222.

Nâng obscura: đổi `OBSCURA_VERSION` và hai SHA-256 trong `docker/browser.Dockerfile`, build lại, rồi chạy bộ test browser thật theo [testing/07-browser.md](testing/07-browser.md).

## Lưu ý

- Gói macOS không ký (codesign). `init` gỡ cờ quarantine của thư mục. Nếu tải bằng trình duyệt và macOS chặn, chạy `xattr -dr com.apple.quarantine <thư mục>` trước `init`.
- Mỗi máy chỉ đăng ký một service (macOS: `com.vela.server`, đổi bằng `VELA_LABEL`; Linux: `vela-server`, đổi bằng `VELA_UNIT`). `service-install` từ chối nếu service đang trỏ tới thư mục khác.
- Tool media (`ffmpeg`, `yt-dlp`, `deno`) cài bằng `brew install` hoặc `apt-get`; service có `PATH` gồm `data/bin` và các thư mục hệ thống.
