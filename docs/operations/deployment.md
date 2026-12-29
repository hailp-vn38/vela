# Triển khai

Hai cách chạy:

| Cách | Khi nào dùng | Công cụ |
| --- | --- | --- |
| Docker Compose | Production trên Linux (hoặc macOS có Docker Desktop) | `install.sh` trong GitHub Release |
| Từ mã nguồn | Phát triển, thử nghiệm | `cargo run` ([Getting started](../getting-started.md)) |

Điều kiện chung: SQLite V1 chỉ cho **một process trên filesystem local**; không NFS/SMB, không chạy nhiều bản cùng ghi một database.

## 1. Cài bằng một lệnh

Cần Docker Engine đang chạy và Docker Compose v2.20+. Máy amd64 hoặc arm64.

```bash
curl -fsSL https://github.com/hailp-vn38/vela/releases/latest/download/install.sh | bash
# tùy chọn: thư mục, cổng, systemd
curl -fsSL https://github.com/hailp-vn38/vela/releases/latest/download/install.sh | bash -s -- --dir /opt/vela --service
```

[`scripts/install.sh`](../../scripts/install.sh) làm theo thứ tự:

1. Kiểm tra môi trường: OS, CPU, `curl`, Docker có cài, daemon chạy và user có quyền, Compose ≥ 2.20, Docker rootless hay không, dung lượng trống, cổng web còn trống.
2. Tải `compose.yaml`, `compose.prod.yaml`, config mẫu và cấu hình Mosquitto **đúng tag release** vào thư mục cài.
3. Ghi `.env`: tên project `vela`, image `ghcr.io/hailp-vn38/vela-server|vela-web:<tag>`, thư mục data/models, `APP_UID`/`APP_GID` (`0:0` với Docker rootless), `WEB_BIND`/`WEB_PORT`.
4. Tạo file còn thiếu, **không ghi đè** file đã có (riêng `public_ws_url` được đổi cổng theo khi chạy lại với `--port` khác): `docker/config.prod.toml` (token, JWT ngẫu nhiên, `public_ws_url` theo IP LAN), `docker/secrets.env` (hai mật khẩu broker), `docker/credential-keys.json` (khóa AES, **phải backup**), `docker/mosquitto/password_file`, `data/`, `models/`.
5. `docker compose pull` rồi `up --wait`. Server không tải model ở bước này nên thường healthy sau vài giây; model được tải sau, trên trang Models của Studio.
6. Với `--service`: cài systemd unit `vela.service` (mục 2).

| Tham số | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `--dir` | `~/vela` (`VELA_DIR`) | Thư mục cài |
| `--version` | tag của release chứa script, không có thì bản mới nhất | Ghim phiên bản |
| `--bind` | `0.0.0.0` | Địa chỉ cổng web; `127.0.0.1` nếu chỉ dùng qua reverse proxy |
| `--port` | `8080` | Cổng Studio và Device |
| `--service` | tắt | Cài systemd unit (Linux) |
| `--no-start` | tắt | Chỉ chuẩn bị file, không pull/chạy |

Thư mục sau khi cài:

```
~/vela/
├── .env                        project, image, cổng, UID, đường dẫn data/models
├── compose.yaml, compose.prod.yaml   thay khi nâng cấp
├── docker/config.prod.toml     config server (600)
├── docker/secrets.env          biến môi trường bí mật (600)
├── docker/credential-keys.json khóa AES (600), phải backup
├── docker/mosquitto/           conf, ACL, password_file
├── data/  models/
```

Sau khi cài:

1. Mở Studio và đăng nhập **ngay** bằng mật khẩu mặc định `admin`; Studio buộc đổi mật khẩu. Trước lúc đó, ai vào được địa chỉ này cũng có thể đổi trước bạn.
2. Tải model trên trang Models, tạo provider và nhập API key trên trang Providers, rồi chọn provider mặc định cho từng loại. Chưa có đủ thì session Voice nhận `503`. File config không nhận các mục này: còn `[providers]` thì server không khởi động.
3. Kiểm tra `server.public_ws_url` trong `docker/config.prod.toml`. Nếu sửa file, áp dụng bằng lệnh đầu tiên dưới đây:

```bash
cd ~/vela
docker compose up -d --force-recreate server   # áp dụng config
docker compose logs -f --tail 100              # log
docker compose ps                              # trạng thái
docker compose down                            # dừng, giữ dữ liệu
```

`.env` đặt sẵn `COMPOSE_PROJECT_NAME` và `COMPOSE_FILE`, nên mọi lệnh `docker compose` chạy thẳng trong thư mục cài.

**Nâng cấp:** chạy lại lệnh cài (thêm `--version <tag>` để chọn bản). Script thay file Compose và tag image, giữ nguyên config, secrets, data.

**Bản cài từ v0.5.0 trở về trước:** config thiếu file khóa nên lưu API key trên web báo "Chưa cấu hình khóa mã hóa credential trên server". Chạy lại script không tự sửa; thêm vào `docker/config.prod.toml` rồi chạy `docker compose up -d --force-recreate server`:

```toml
[deployment]
credential_keys_file = "/app/docker/credential-keys.json"
```

Thông số chính:

| Mục | Giá trị |
| --- | --- |
| Web | `http://<host>:8080`: nginx phục vụ Studio, proxy `/api`, `/v1`, `/voice`, `/mcp`, `/health`, `/ready` |
| Backend | Không publish cổng ra host; healthcheck `GET /ready` |
| `server.public_ws_url` | Địa chỉ Device với tới được, ví dụ `ws://<lan-ip>:8080/voice/v1/` |

Image không chứa secret (`.dockerignore` loại `config.toml`, `docker/config.prod.toml`, `docker/secrets.env`, `docker/credential-keys.json`).

## 2. systemd

Container có `restart: unless-stopped` nên tự lên lại khi Docker khởi động; unit systemd không bắt buộc. Dùng `--service` khi cần `systemctl start|stop|status vela` hoặc khi thư mục cài nằm trên ổ mount riêng: unit có `RequiresMountsFor=<thư mục cài>` nên chỉ chạy sau khi ổ đã mount.

- Docker thường: `/etc/systemd/system/vela.service` (cần `sudo`), `WantedBy=multi-user.target`.
- Docker rootless: `~/.config/systemd/user/vela.service`, dùng `systemctl --user`; script bật `loginctl enable-linger` để chạy khi chưa đăng nhập.
- Unit là `Type=oneshot` + `RemainAfterExit=yes`: `ExecStart` chạy `docker compose up -d`, `ExecStop` chạy `docker compose down`. `TimeoutStartSec=40min` dài hơn `start_period` 30 phút của healthcheck, vì web chờ server healthy.

## 3. Build image tại chỗ

Từ checkout mã nguồn:

```bash
docker compose -f compose.yaml build server web
# máy khác kiến trúc:
DOCKER_DEFAULT_PLATFORM=linux/amd64 docker compose -f compose.yaml build server web
docker save vela-server:local vela-web:local | gzip > images.tar.gz
# trên server: gunzip -c images.tar.gz | docker load, đặt VELA_SERVER_IMAGE/VELA_WEB_IMAGE trong .env, rồi docker compose up -d --no-build
```

Release (`.github/workflows/release.yml`, khi push tag `v*`) đẩy image đa kiến trúc lên `ghcr.io/hailp-vn38/` và đính `install.sh` đã ghim tag vào GitHub Release. Package GHCR phải để **public** thì `install.sh` mới pull được không cần đăng nhập.

Image production có `ffmpeg`, `ffprobe`, `yt-dlp`, `deno` ghim phiên bản và kiểm SHA-256; nâng cấp bằng release mới.

## 4. Browser (crawl, site auth)

Bản Docker không kèm trình duyệt. Module browser chỉ nối tới endpoint CDP do bạn tự chạy: nhập endpoint ở **Hệ thống → Cài đặt hệ thống** → *Endpoint trình duyệt*. Role chưa cấu hình báo `Unavailable`. Không mở cổng CDP ra mạng: CDP không có xác thực. Nếu `config.toml` còn section `[browser.trusted]`, xóa section đó trước khi nâng cấp, vì server từ chối khởi động.

## 5. Device Push (MQTT, tùy chọn)

Server và client dùng hai tài khoản broker riêng ở **Hệ thống → Cài đặt hệ thống** → *Device Push*; password nhập trên web hoặc qua `VOICE_DEVICE_PUSH_BROKER_PASSWORD`/`VOICE_DEVICE_PUSH_CLIENT_PASSWORD`.

- Broker ngoài (HiveMQ Cloud): `broker_url = "mqtts://<host>:8883"`, `endpoint = "<host>:8883"`, `web_endpoint = "wss://<host>:8884/mqtt"` nếu trình duyệt kết nối trực tiếp. Không cần Docker.
- Mosquitto trong Compose: `install.sh` đã tạo password/ACL nhưng không tạo chứng chỉ TLS. Đặt `MQTT_TLS_CERT` và `MQTT_TLS_KEY` trong `.env` (mặc định `docker/mosquitto/tls/fullchain.pem` và `privkey.pem`); thiếu hai file này thì Mosquitto không khởi động. Sau đó thêm `COMPOSE_PROFILES=push` vào `.env` rồi `docker compose up -d`. Trên web đặt địa chỉ broker cho server `mqtt://mosquitto:1883`, tài khoản `vela-server` và `vela-device`; TLS công khai `8883`.

Hướng dẫn đầy đủ: [device-push-mqtt-setup.md](../device-push-mqtt-setup.md).

## 6. Mạng, HTTPS và microphone

- Studio qua LAN/Tailscale/proxy TLS không cần sửa config: server tin origin local hoặc IP private, origin trùng `Host` + `X-Forwarded-Proto`, hoặc nằm trong `server.trusted_origins`.
- Microphone của trình duyệt chỉ hoạt động trên HTTPS. Với Tailscale: `sudo tailscale serve --bg --https=10443 http://127.0.0.1:8080`.
- `server.public_ws_url` là URL **Device** nhận qua OTA, không ảnh hưởng Studio; giữ ở địa chỉ Device với tới được (thường LAN). ESP32 không vào được Tailscale.
- Reverse proxy phải chuyển WebSocket (`Upgrade`), giữ `Host`/`X-Forwarded-Proto` và nên che query của `/voice/v1/` trong access log.

## 7. Checklist trước khi mở ra mạng

- [ ] Đổi Admin Password mặc định; `api.jwt_secret` ngẫu nhiên ≥ 32 ký tự
- [ ] `auth.token` khác rỗng nếu voice endpoint lộ ra ngoài LAN
- [ ] Backup `docker/credential-keys.json` / `credential-keys.json` ở nơi tách khỏi database
- [ ] `server.public_ws_url` đúng địa chỉ Device
- [ ] Healthcheck `/ready` trả 200
- [ ] Lịch backup database và vault ([backup-restore-upgrade.md](backup-restore-upgrade.md))
- [ ] Rà [security-hardening.md](security-hardening.md)
