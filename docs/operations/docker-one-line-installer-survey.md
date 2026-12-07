# Khảo sát: One-line Installer + Bootstrap Script + systemd (Docker Compose)

Ngày: 2026-12-07. Mục tiêu: một lệnh `curl ... | bash` cài Vela bằng Docker Compose trên máy Linux mới,
tạo `config.toml`, thư mục dữ liệu, kiểm tra môi trường Docker, và (tùy chọn) chạy như systemd service.

> **Đã quyết (2026-12-07):** repo chuyển public; bỏ container browser khỏi Docker; `scripts/` chỉ còn
> `agent-test.sh` (+ `prune-target-artifacts.py` nó cần) và `install.sh`; bỏ gói native. Installer tải file
> Compose của tag trực tiếp từ repo thay vì bundle tarball. Cách dùng hiện hành: [deployment.md](deployment.md).
> Phần dưới là khảo sát gốc, nhắc tới các script đã xóa.

## 1. Hiện trạng: đã có gì

| Thành phần | File | Làm được | Thiếu cho one-line install |
|---|---|---|---|
| Image đa kiến trúc | `.github/workflows/release.yml` | Đẩy `ghcr.io/<owner>/vela-server`, `vela-web` (amd64 + arm64), tag `vX` và `latest` | Repo **private** ⇒ image GHCR mặc định private; image `vela-browser` **chưa được publish** |
| Bootstrap config | `scripts/prod-init.sh` | Idempotent: sinh token, JWT, `credential-keys.json`, mật khẩu MQTT (hash qua `mosquitto_passwd`), thư mục data/models, `.env` registry | Chạy trong **checkout** (đọc `docker/*.example`), cần `python3`, đường dẫn mặc định `/mnt/storage/...` |
| Wrapper compose | `scripts/compose.sh` | `up --wait`, tự nhận rootless Docker (`APP_UID`), logs/status/tools-update | Gọi `check-docker-storage.py` (bắt buộc `/mnt/storage`), dùng `compose.yaml` có `build:` |
| Gói offline | `output/homelab-deploy/install.sh` (gitignored) | `docker load` từ `images.tar.gz`, tạo thư mục, `up --no-build --wait` | Thủ công (rsync), chứa secrets, chỉ amd64 |
| Cài native + systemd | `scripts/release/vela.sh` | `init`, `service-install [--daemon]` (systemd user/system, launchd), `import-from` | Không dùng Docker |

Kết luận: ~70% logic đã tồn tại nhưng **gắn với checkout và homelab**. Việc chính là đóng gói lại thành
một bundle độc lập với mã nguồn, không phải viết mới từ đầu.

## 2. Vấn đề chặn (phải quyết trước khi làm)

1. **Repo và image private.** `curl https://raw.githubusercontent.com/...` và `docker pull ghcr.io/...`
   đều cần token. Lựa chọn:
   - (a) Để public package GHCR + đặt `install.sh` làm asset của GitHub Release (asset release của repo private
     vẫn cần token) ⇒ thực tế cần repo public hoặc một repo/host public riêng cho installer.
   - (b) Giữ private: installer nhận `GITHUB_TOKEN` (scope `read:packages`, `repo`), chạy `docker login ghcr.io`.
     Lệnh không còn "một dòng" thật sự.
   - (c) Bundle offline (`images.tar.gz`) như homelab hiện tại — không cần registry, nhưng nặng và không update được bằng pull.
2. **`compose.prod.yaml` không chạy được khi không có mã nguồn.** `browser-crawl` và `browser-site-auth`
   không nằm trong profile và có `pull_policy: build` ⇒ `up` sẽ cố build `docker/browser.Dockerfile`. Cần
   publish `vela-browser` trong release, hoặc đưa hai service này vào profile `browser` trong bundle.
3. **Đường dẫn homelab cứng.** `/mnt/storage/...`, `check-docker-storage.py`, subnet cố định
   `172.30.50–53.0/24` (có thể đụng mạng LAN/VPN của người dùng).

## 3. Thiết kế đề xuất

### 3.1 Phân phối

Release thêm hai asset (cùng `SHA256SUMS` hiện có):

- `install.sh` — bootstrap, toàn bộ thân script bọc trong `main() { ... }; main "$@"` để `curl | bash` bị
  ngắt giữa chừng không chạy nửa script.
- `vela-docker-<ver>.tar.gz` — `compose.yaml` (chỉ `image:`, không `build:`), `config.example.toml`,
  `secrets.env.example`, `mosquitto/*.conf`, `acl_file`, script CLI `vela`.

```bash
curl -fsSL https://github.com/<owner>/vela/releases/latest/download/install.sh | bash
# hoặc có tham số
curl -fsSL .../install.sh | bash -s -- --dir /opt/vela --version v0.2.0 --service
```

`install.sh` tải bundle **cùng version**, kiểm tra SHA256 trước khi giải nén. Ghim version, không pull `latest` ngầm.

### 3.2 Bố cục cài đặt

```
/opt/vela/                 (hoặc ~/vela khi không có sudo)
├── compose.yaml           thuộc bundle, bị ghi đè khi update
├── .env                   VELA_VERSION, image, WEB_BIND/PORT, APP_UID — của người dùng
├── config.toml            sinh từ example, chmod 600 — của người dùng
├── secrets.env            chmod 600
├── credential-keys.json   chmod 600, PHẢI backup
├── mosquitto/             conf (bundle) + password_file (sinh)
├── data/                  bind mount /app/data
├── models/                bind mount /app/models (~2.6 GB, provider tự tải lần đầu)
└── bin/vela               CLI: up|down|logs|status|update|backup|uninstall
```

Quy tắc giống `prod-init.sh`: file của người dùng **chỉ tạo khi chưa có, không bao giờ ghi đè**;
file thuộc bundle thay thế khi update.

### 3.3 Luồng bootstrap

1. Kiểm tra môi trường (mục 4). Lỗi chặn ⇒ dừng, in cách sửa.
2. Tải + verify bundle, giải nén vào `--dir`.
3. Sinh secrets (token, JWT, AES key, mật khẩu MQTT) bằng `openssl rand` hoặc `/dev/urandom` (bỏ phụ thuộc `python3`).
4. Điền `config.toml`: `public_ws_url` từ IP LAN (`ip route get 1.1.1.1`), hỏi provider key nếu có TTY,
   không có TTY thì để placeholder và in cảnh báo.
5. Hash mật khẩu MQTT bằng `docker run eclipse-mosquitto mosquitto_passwd` (như hiện tại).
6. `docker compose pull` ⇒ `up -d --wait --wait-timeout 1800`.
7. Tùy chọn `--service`: cài systemd unit (mục 5).
8. In tóm tắt: URL Studio, URL WebSocket cho Device, vị trí `credential-keys.json` cần backup.

Cờ cần có: `--dir`, `--version`, `--service`, `--no-start`, `--yes` (không hỏi), `--dry-run`.

**Tránh trùng lặp:** tách phần sinh secrets của `prod-init.sh` thành hàm dùng chung (ví dụ
`scripts/lib/bootstrap.sh`) để `prod-init.sh` và bundle cùng gọi, thay vì có hai bản logic lệch nhau.

## 4. Kiểm tra môi trường Docker

| Kiểm tra | Lệnh | Mức |
|---|---|---|
| OS Linux, systemd có mặt | `uname -s`, `[ -d /run/systemd/system ]` | chặn / chỉ cảnh báo nếu không `--service` |
| Kiến trúc amd64/arm64 | `uname -m` | chặn |
| Docker cài đặt | `command -v docker` | chặn — **không** tự cài; in lệnh `get.docker.com` hoặc hỏi xác nhận |
| Daemon chạy + quyền | `docker info` (phân biệt "not running" và "permission denied" ⇒ gợi ý nhóm `docker`) | chặn |
| Compose v2 | `docker compose version` ≥ 2.20 (cần `--wait`, `--wait-timeout`, `bind.create_host_path`) | chặn |
| Rootless hay rootful | `docker info --format '{{.SecurityOptions}}'` | quyết định `APP_UID` và loại unit systemd |
| Dung lượng đĩa | `df` tại `--dir` và Docker root ≥ ~10 GB (image + 2.6 GB model) | cảnh báo |
| RAM | `/proc/meminfo` — 2 browser × 2 GB + server | cảnh báo < 6 GB |
| Cổng trống | `ss -ltn` cho 8080, 8883, 1883 | chặn nếu bận (gợi ý `WEB_PORT`) |
| Subnet đụng | `ip route` so với `172.30.50–53.0/24` | cảnh báo, cho đổi qua `.env` |
| Truy cập registry | `docker manifest inspect <image>:<ver>` | chặn (bắt lỗi private/token sớm) |
| `curl`, `tar`, `sha256sum`/`openssl` | `command -v` | chặn |

Nên đóng gói thành lệnh `vela doctor` để chạy lại sau khi cài.

## 5. systemd với Docker Compose: đánh giá

`restart: unless-stopped` đã giúp container tự lên khi Docker daemon khởi động lại, nên unit systemd **không
bắt buộc**. Giá trị thật của unit:

- `RequiresMountsFor=` — chờ ổ dữ liệu (ví dụ `/mnt/storage`) mount xong; thiếu cái này Docker có thể bind mount
  thư mục rỗng hoặc fail khi boot. Đây là lý do mạnh nhất cho homelab hiện tại.
- Lệnh thống nhất `systemctl start|stop|status vela`, log vòng đời trong journal.

Unit đề xuất (rootful):

```ini
[Unit]
Description=Vela (Docker Compose)
Requires=docker.service
After=docker.service network-online.target
Wants=network-online.target
RequiresMountsFor=/opt/vela

[Service]
Type=oneshot
RemainAfterExit=yes
WorkingDirectory=/opt/vela
ExecStart=/usr/bin/docker compose -p vela up -d --remove-orphans
ExecStop=/usr/bin/docker compose -p vela down
TimeoutStartSec=300

[Install]
WantedBy=multi-user.target
```

Lưu ý:

- **Không** dùng `--wait` trong `ExecStart`: lần chạy đầu tải model tới 30 phút (`start_period: 30m`) sẽ vượt
  `TimeoutStartSec`. Chờ ready để `vela up`/installer làm.
- Rootless Docker: phải là **user unit** (`~/.config/systemd/user/`, `After=docker.service` của user,
  `loginctl enable-linger`) — đúng mô hình `vela.sh service-install` đang làm; tái sử dụng logic đó.
- Không chạy `Type=simple` với `compose up` foreground: systemd và restart policy cùng quản lý vòng đời,
  khó đoán khi container crash.

## 6. Bảo mật của `curl | bash`

- HTTPS + `-fsSL`; ghim version; verify SHA256 bundle (ký `cosign`/minisign là bước sau).
- Bọc `main()`; `set -euo pipefail`; `umask 077` khi ghi secrets.
- Chỉ dùng `sudo` cho đúng bước cần (tạo `/opt/vela`, cài unit hệ thống); mặc định không cần root khi cài vào `~`.
- Không gửi telemetry; không in secrets ra màn hình (chỉ in đường dẫn file).
- Mặc định `WEB_BIND=127.0.0.1`; mở LAN là lựa chọn có chủ đích (`--bind 0.0.0.0`) vì Device cần truy cập.

## 7. So sánh phương án

| | Docker one-liner (đề xuất) | Native `vela.sh` (đã có) | Bundle offline (homelab) |
|---|---|---|---|
| Phụ thuộc máy | Docker + Compose | bash, curl, python3, glibc ≥ 2.35 | Docker |
| Browser module (Chromium) | Có (container cô lập) | Không | Có nếu build sẵn |
| MQTT broker | Có (profile `push`) | Tự lo | Có |
| Update | `vela update` = đổi tag + pull | tải gói + `import-from` | rsync tarball |
| systemd | Unit oneshot quanh compose | Có sẵn | Không |
| Công sức còn lại | Trung bình | ~0 | ~0 |

Docker là cách hợp lý để có đủ tính năng (browser, MQTT) trên server; native vẫn hữu ích cho macOS/máy nhỏ.
Cần chấp nhận duy trì hai đường cài, hoặc ghi rõ đường nào là chính.

## 8. Lộ trình và ước lượng

1. Release: publish `vela-browser`; đóng gói `vela-docker-<ver>.tar.gz` + `install.sh` vào release — ~0.5 ngày.
2. Tách logic sinh secrets dùng chung với `prod-init.sh` — ~0.5 ngày.
3. `install.sh` + kiểm tra môi trường (`vela doctor`) — ~1–1.5 ngày.
4. CLI `vela` (up/down/logs/status/update/backup/uninstall) + systemd unit (rootful & rootless) — ~1 ngày.
5. Kiểm thử trên VM sạch Ubuntu 24.04 / Debian 12, amd64 + arm64, rootful + rootless; thêm job CI chạy
   installer trên runner Ubuntu với image vừa build — ~1 ngày.

Tổng: khoảng 4–5 ngày công.

## 9. Câu hỏi mở

1. Public hóa image GHCR + installer, hay giữ private và nhận token? (quyết định mục 2.1 — chặn mọi thứ khác)
2. Thư mục mặc định: `/opt/vela` (cần sudo) hay `~/vela`?
3. Browser module bật mặc định hay để profile tùy chọn (tốn ~4 GB RAM)?
4. MQTT (`push`) bật mặc định? Cần chứng chỉ TLS ⇒ installer có sinh self-signed không?
5. Có giữ bundle offline cho máy không ra Internet không?
