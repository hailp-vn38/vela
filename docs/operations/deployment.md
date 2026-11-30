# Triển khai

Ba cách chạy production. Chọn một:

| Cách | Khi nào dùng | Công cụ |
| --- | --- | --- |
| Gói native | Máy đơn (Mac, Linux), không muốn Docker | `vela.sh` trong gói Release |
| Docker Compose | Server Linux, muốn cô lập và nginx sẵn | `scripts/compose.sh` |
| Từ mã nguồn | Phát triển, thử nghiệm | `cargo run` ([Getting started](../getting-started.md)) |

Điều kiện chung: SQLite V1 chỉ cho **một process trên filesystem local**; không NFS/SMB, không chạy nhiều bản cùng ghi một database.

## 1. Gói native

Mỗi GitHub Release có `vela-<tag>-macos-arm64`, `-linux-x86_64`, `-linux-aarch64` (Linux cần glibc 2.35+). Mỗi gói tự chứa: config, secrets, dữ liệu, model và log nằm cạnh `vela.sh`. Cần `bash`, `curl`, `python3`; chạy nền cần `launchd` hoặc `systemd`.

```bash
shasum -a 256 -c vela-<tag>-macos-arm64.tar.gz.sha256   # Linux: sha256sum -c
tar -xzf vela-<tag>-macos-arm64.tar.gz && cd vela-<tag>-macos-arm64
./vela.sh init            # tạo config.toml, secrets.env, credential-keys.json còn thiếu
# sửa config.toml (khóa provider, server.public_ws_url) và secrets.env
./vela.sh run             # foreground: web UI + server
./vela.sh service-install # chạy nền, tự khởi động
```

`service-install` tạo LaunchAgent (macOS) hoặc systemd user service (Linux, bật `loginctl enable-linger`). Máy chủ không ai đăng nhập dùng `--daemon` (cần `sudo`, chạy từ lúc boot). macOS nên tắt sleep. Gói macOS không ký: nếu bị chặn, `xattr -dr com.apple.quarantine <thư mục>`.

| Cổng | Thành phần |
| --- | --- |
| 8080 | Web UI (proxy Python có sẵn) chuyển tiếp `/api`, `/voice`, `/mcp`, `/health`, `/ready` |
| 8000 | Server, chỉ nghe `127.0.0.1`, mở sau khi mọi model tải xong (trong lúc đó API trả 502 có giải thích) |

`server.public_ws_url` phải trỏ vào cổng web mà Device truy cập được, ví dụ `ws://<lan-ip>:8080/voice/v1/`.

Biến trong `secrets.env`: `VELA_WEB_PORT` (8080), `VELA_WEB_BIND` (`127.0.0.1`; đặt `0.0.0.0` để Device trong LAN vào được), `VELA_WEB` (`0` để chỉ chạy server). Proxy Python chưa hỗ trợ HTTPS; cần TLS hoặc tải cao thì đặt `VELA_WEB=0` và dùng nginx với `./vela.sh web-config` (nginx đọc được thư mục `web/`; trên Linux đặt gói ở `/opt/vela`).

| Việc | Lệnh |
| --- | --- |
| Sửa config rồi áp dụng | `./vela.sh restart` |
| Trạng thái | `./vela.sh status` |
| Log | `./vela.sh logs` (file trong `logs/`) |
| Kiểm tra thư mục | `./vela.sh check` |
| Dừng / chạy | `./vela.sh stop` / `./vela.sh start` |
| Gỡ service (giữ file) | `./vela.sh service-uninstall` |

Mỗi máy chỉ đăng ký một service (`com.vela.server` hoặc `vela-server`; đổi bằng `VELA_LABEL`/`VELA_UNIT`). Chi tiết đầy đủ: [native-install.md](../native-install.md). Nâng cấp: [backup-restore-upgrade.md](backup-restore-upgrade.md).

## 2. Docker Compose

Compose có production và test; nginx phục vụ Studio và proxy API/WS. Dùng wrapper từ thư mục gốc:

```bash
./scripts/prod-init.sh --registry <namespace>   # tạo config/secrets/khóa/thư mục/.env còn thiếu (không ghi đè)
# sửa docker/config.prod.toml: provider key, server.public_ws_url
./scripts/compose.sh prod pull
./scripts/compose.sh prod up
./scripts/compose.sh prod logs
./scripts/compose.sh prod down all     # gỡ stack, giữ dữ liệu
```

`prod-init.sh` sinh token ngẫu nhiên, `docker/credential-keys.json` (khóa AES, **phải backup**), `runtime/kokoro-vi`, thư mục data/models và `.env`. Muốn build tại chỗ, bỏ `--registry` và chạy `./scripts/compose.sh prod build`.

Thông số chính:

| Mục | Giá trị |
| --- | --- |
| Web | `http://127.0.0.1:8080`; đổi bằng `WEB_PORT` trong `.env` |
| Backend | Không publish cổng ra host; healthcheck `GET /ready` |
| Dữ liệu/model | `VOICE_PROD_DATA_DIR`, `VOICE_PROD_MODELS_DIR` (mặc định dưới `/mnt/storage/ai-agent-voice/docker/prod/`) |
| Image | `VELA_SERVER_IMAGE`, `VELA_WEB_IMAGE` (mặc định `vela-server:local`, `vela-web:local`) |
| Mount chỉ đọc | `docker/credential-keys.json`, `runtime/kokoro-vi` (phải có trước khi chạy) |
| UID/GID | `APP_UID`, `APP_GID`; `compose.sh` tự chọn `0:0` cho Docker rootless |

Image không chứa secret (`.dockerignore` loại `config.toml`, `docker/config.prod.toml`, `docker/secrets.env`, `docker/credential-keys.json`).

### Build cho máy khác kiến trúc

```bash
DOCKER_DEFAULT_PLATFORM=linux/amd64 docker compose -f compose.yaml build server web
docker save vela-server:local vela-web:local | gzip > images.tar.gz
# trên server: gunzip -c images.tar.gz | docker load && ./scripts/compose.sh prod up
```

Hoặc `docker tag`/`docker push` lên registry và đặt `VELA_SERVER_IMAGE`/`VELA_WEB_IMAGE`. Release đẩy image đa kiến trúc lên `ghcr.io/<owner>/`.

### Công cụ media

Image production có `ffmpeg`, `ffprobe`, `yt-dlp`, `deno` ghim phiên bản và kiểm SHA-256. Khi yt-dlp hỏng vì YouTube đổi: `./scripts/compose.sh prod tools-update` tải bản mới vào `data/bin` (xóa `data/bin/yt-dlp` để quay lại bản trong image).

## 3. Browser (crawl, site auth)

Module browser chỉ nối tới trình duyệt CDP chạy riêng (Obscura), mỗi role một container.

- Dev/native: `docker compose -f compose.dev-browser.yaml up -d --build`, rồi đặt `[browser.crawl]` `http://127.0.0.1:9222`, `[browser.site_auth]` `:9223`, `[browser.trusted]` `:9224`. Container chặn mạng private nên không mở được trang phục vụ từ chính máy.
- Production Compose: `browser-crawl`, `browser-site-auth`, và `browser-muse` khi `COMPOSE_PROFILES=muse-browser`. Mỗi role có network CDP `internal` riêng, không publish 9222.
- Nâng Obscura: đổi `OBSCURA_VERSION` và hai SHA-256 trong `docker/browser.Dockerfile`, build lại, chạy [test browser thật](../testing/07-browser.md).

Role chưa cấu hình báo `Unavailable`.

## 4. Device Push (MQTT, tùy chọn)

Server và client dùng hai tài khoản broker riêng trong `[device_push]`; password qua `VOICE_DEVICE_PUSH_BROKER_PASSWORD`/`VOICE_DEVICE_PUSH_CLIENT_PASSWORD`.

- Broker ngoài (HiveMQ Cloud): `broker_url = "mqtts://<host>:8883"`, `endpoint = "<host>:8883"`, `web_endpoint = "wss://<host>:8884/mqtt"` nếu trình duyệt kết nối trực tiếp. Không cần Docker.
- Mosquitto trong Compose: `COMPOSE_PROFILES=push` sau khi `prod-init.sh` tạo password/ACL; server nối nội bộ `mqtt://mosquitto:1883`, TLS công khai `8883`.

Hướng dẫn đầy đủ: [device-push-mqtt-setup.md](../device-push-mqtt-setup.md). Kiểm tra: `scripts/agent-test.sh run -- scripts/docker/mqtt-broker-smoke.sh`.

## 5. Mạng, HTTPS và microphone

- Studio qua LAN/Tailscale/proxy TLS không cần sửa config: server tin origin local hoặc IP private, origin trùng `Host` + `X-Forwarded-Proto`, hoặc nằm trong `server.trusted_origins`.
- Microphone của trình duyệt chỉ hoạt động trên HTTPS. Với Tailscale: `sudo tailscale serve --bg --https=10443 http://127.0.0.1:8080`.
- `server.public_ws_url` là URL **Device** nhận qua OTA, không ảnh hưởng Studio; giữ ở địa chỉ Device với tới được (thường LAN). ESP32 không vào được Tailscale.
- Reverse proxy phải chuyển WebSocket (`Upgrade`), giữ `Host`/`X-Forwarded-Proto` và nên che query của `/voice/v1/` trong access log.

## 6. Checklist trước khi mở ra mạng

- [ ] Đổi Admin Password mặc định; `api.jwt_secret` ngẫu nhiên ≥ 32 ký tự
- [ ] `auth.token` khác rỗng nếu voice endpoint lộ ra ngoài LAN
- [ ] Backup `docker/credential-keys.json` / `credential-keys.json` ở nơi tách khỏi database
- [ ] `server.public_ws_url` đúng địa chỉ Device
- [ ] Healthcheck `/ready` trả 200
- [ ] Lịch backup database và vault ([backup-restore-upgrade.md](backup-restore-upgrade.md))
- [ ] Rà [security-hardening.md](security-hardening.md)

## 7. Kiểm thử Docker

`scripts/agent-test.sh run -- bash scripts/compose.sh test run` chạy check và smoke test trong môi trường test riêng và **xóa dữ liệu test** khi teardown. Không dùng dữ liệu production cho stack test.
