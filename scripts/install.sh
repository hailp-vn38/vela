#!/usr/bin/env bash
# Install or upgrade Vela with Docker Compose.
#   curl -fsSL https://github.com/hailp-vn38/vela/releases/latest/download/install.sh | bash
#   curl -fsSL .../install.sh | bash -s -- --dir /opt/vela --service
# Safe to run again: it replaces the Compose files and image tags, never secrets or data. In an existing
# config it only moves the port of public_ws_url when --port changes it.
# Guide: docs/operations/deployment.md
set -euo pipefail

default_version=  # set by the release workflow to the tag the script is attached to
repo=${VELA_REPO:-hailp-vn38/vela}
mosquitto_image=${VELA_MOSQUITTO_IMAGE:-eclipse-mosquitto:2.0.22}

usage() {
  cat <<'EOF'
Usage: install.sh [--dir DIR] [--version TAG] [--bind ADDR] [--port PORT] [--service] [--no-start]

  --dir DIR      Install directory (default: ~/vela, or $VELA_DIR)
  --version TAG  Release tag, e.g. v0.3.0 (default: this script's release, else the latest)
  --bind ADDR    Address the web port listens on (default: 0.0.0.0 so devices on the LAN connect)
  --port PORT    Web port for Studio and devices (default: 8080)
  --service      Install a systemd unit that starts the stack at boot (Linux)
  --no-start     Prepare files only; do not pull images or start containers
EOF
}

say() { printf '%s\n' "$*"; }
warn() { printf 'warning  %s\n' "$*" >&2; }
die() { printf 'error    %s\n' "$*" >&2; exit 1; }
created() { printf 'created  %s\n' "$1"; }
kept() { printf 'kept     %s\n' "$1"; }
random_token() { head -c 32 /dev/urandom | base64 | tr -d '\n=' | tr '+/' '-_'; }

check_environment() {
  case "$(uname -s)" in Linux | Darwin) ;; *) die "unsupported OS $(uname -s); use Linux or macOS" ;; esac
  case "$(uname -m)" in x86_64 | amd64 | aarch64 | arm64) ;; *) die "unsupported CPU $(uname -m); images exist for amd64 and arm64" ;; esac
  for tool in curl sed base64 head; do
    command -v "$tool" >/dev/null || die "$tool is required"
  done
  command -v docker >/dev/null || die "Docker is not installed: https://docs.docker.com/engine/install/"
  local info
  if ! info=$(docker info 2>&1); then
    if grep -qi 'permission denied' <<<"$info"; then
      die "no permission to use Docker; run: sudo usermod -aG docker $(id -un), then log in again"
    fi
    die "the Docker daemon is not running (docker info failed)"
  fi
  local compose
  compose=$(docker compose version --short 2>/dev/null) || die "Docker Compose v2 is required: https://docs.docker.com/compose/install/"
  compose=${compose#v}
  local major=${compose%%.*} minor=${compose#*.}
  minor=${minor%%.*}
  (( major > 2 || (major == 2 && minor >= 20) )) || die "Docker Compose $compose is too old; 2.20 or newer is required"
  if docker info --format '{{.SecurityOptions}}' 2>/dev/null | grep -q rootless; then
    rootless=1
  fi
  say "docker   $(docker version --format '{{.Server.Version}}'), compose $compose${rootless:+, rootless}"
}

check_host() {
  local free_kb
  free_kb=$(df -Pk "$dir" | awk 'NR == 2 { print $4 }')
  if (( free_kb < 10 * 1024 * 1024 )); then
    warn "less than 10 GB free in $dir; images and the models you download need about 6 GB"
  fi
  if command -v ss >/dev/null && [[ -n $(ss -ltnH "sport = :$port" 2>/dev/null) ]] \
    && [[ -z $(docker compose ps --quiet 2>/dev/null) ]]; then
    warn "port $port is already in use; pass --port to choose another"
  fi
}

latest_version() {
  local url
  url=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest") \
    || die "cannot reach GitHub to find the latest release"
  [[ $url == */releases/tag/* ]] || die "no release found for $repo"
  printf '%s\n' "${url##*/}"
}

fetch() {
  curl -fsSL --retry 3 -o "$1.tmp" "https://raw.githubusercontent.com/$repo/$version/$1" \
    || die "cannot download $1 for $version"
  mv "$1.tmp" "$1"
}

env_set() {
  if grep -q "^$1=" .env; then
    sed -i.bak "s|^$1=.*|$1=$2|" .env && rm -f .env.bak
  else
    printf '%s=%s\n' "$1" "$2" >> .env
  fi
}
env_default() { grep -q "^$1=" .env || printf '%s=%s\n' "$1" "$2" >> .env; }
env_get() { sed -n "s/^$1=//p" .env | head -n 1; }

lan_address() {
  local address=""
  if command -v ip >/dev/null; then
    address=$(ip -4 route get 1.1.1.1 2>/dev/null | awk '{ for (i = 1; i < NF; i++) if ($i == "src") print $(i + 1) }')
  elif command -v ipconfig >/dev/null; then
    address=$(ipconfig getifaddr en0 2>/dev/null || true)
  fi
  printf '%s\n' "${address:-127.0.0.1}"
}

write_env() {
  local owner
  owner=$(tr '[:upper:]' '[:lower:]' <<<"${repo%%/*}")
  touch .env
  old_port=$(env_get WEB_PORT)
  env_set COMPOSE_PROJECT_NAME vela
  env_set COMPOSE_FILE compose.yaml:compose.prod.yaml
  env_set VELA_SERVER_IMAGE "ghcr.io/$owner/vela-server:$version"
  env_set VELA_WEB_IMAGE "ghcr.io/$owner/vela-web:$version"
  env_default VOICE_PROD_DATA_DIR "$dir/data"
  env_default VOICE_PROD_MODELS_DIR "$dir/models"
  # Rootless Docker maps container root to this host user; rootful Docker runs as the host user.
  if [[ -n ${rootless:-} ]]; then
    env_default APP_UID 0 && env_default APP_GID 0
  else
    env_default APP_UID "$(id -u)" && env_default APP_GID "$(id -g)"
  fi
  if [[ -n $bind ]]; then env_set WEB_BIND "$bind"; else env_default WEB_BIND 0.0.0.0; fi
  if [[ -n $port ]]; then env_set WEB_PORT "$port"; else env_default WEB_PORT 8080; fi
  bind=$(env_get WEB_BIND) port=$(env_get WEB_PORT)
}

init_files() {
  umask 077
  local config=docker/config.prod.toml host
  if [[ -e $config ]]; then
    kept "$config"
    # Devices get this URL over OTA, so it has to follow the web port.
    if [[ -n $old_port && $old_port != "$port" ]]; then
      if grep -Eq "^public_ws_url = \"ws://[^/\"]*:$old_port/" "$config"; then
        sed -i.bak -E "s|^(public_ws_url = \"ws://[^/\"]*):$old_port/|\1:$port/|" "$config" && rm -f "$config.bak"
        config_changed=1
        say "updated  public_ws_url in $config to port $port"
      else
        warn "the web port is now $port; check server.public_ws_url in $config"
      fi
    fi
  else
    host=$([[ $bind == 127.0.0.1 ]] && echo 127.0.0.1 || lan_address)
    sed -e "s|REPLACE_WITH_VOICE_TOKEN|$(random_token)|" \
        -e "s|REPLACE_WITH_RANDOM_JWT_SECRET_OF_32_CHARS_OR_MORE|$(random_token)|" \
        -e "s|^public_ws_url = .*|public_ws_url = \"ws://$host:$port/voice/v1/\"|" \
        docker/config.prod.example.toml > "$config"
    created "$config"
  fi

  if [[ -e docker/secrets.env ]]; then
    kept docker/secrets.env
  else
    cp docker/secrets.env.example docker/secrets.env
    printf 'VOICE_DEVICE_PUSH_BROKER_PASSWORD=%s\nVOICE_DEVICE_PUSH_CLIENT_PASSWORD=%s\n' \
      "$(random_token)" "$(random_token)" >> docker/secrets.env
    created docker/secrets.env
  fi

  local keys=docker/credential-keys.json
  if [[ -e $keys ]]; then
    kept "$keys"
  else
    printf '{"current_version": 1, "keys": {"1": "%s"}}\n' "$(head -c 32 /dev/urandom | base64 | tr -d '\n')" > "$keys"
    created "$keys (back it up: stored credentials cannot be decrypted without it)"
  fi

  # Wiki sync mounts these even when it is off; leave them empty until you enable it.
  for file in docker/wiki-deploy-key docker/github-known-hosts; do
    [[ -e $file ]] || { : > "$file"; created "$file (empty)"; }
  done
  chmod 600 "$config" docker/secrets.env "$keys"

  local password_file=docker/mosquitto/password_file
  if [[ -e $password_file ]]; then
    kept "$password_file"
  elif [[ -z $start ]]; then
    warn "skipped $password_file (needs Docker); run the installer again without --no-start"
  else
    # Passwords go through stdin, so only their hashes are written and none reach a command line.
    local temp="$password_file.tmp" create=-c name
    for name in BROKER:vela-server CLIENT:vela-device; do
      sed -n "s/^VOICE_DEVICE_PUSH_${name%%:*}_PASSWORD=//p" docker/secrets.env | head -n 1 \
        | awk '{ print; print }' \
        | docker run --rm -i --user "$(env_get APP_UID):$(env_get APP_GID)" --entrypoint mosquitto_passwd \
            -v "$dir/docker/mosquitto:/mosquitto/config" "$mosquitto_image" \
            $create "/mosquitto/config/$(basename "$temp")" "${name#*:}" >/dev/null
      create=""
    done
    chmod 644 "$temp" && mv "$temp" "$password_file"
    created "$password_file"
  fi

  umask 022
  for path in "$(env_get VOICE_PROD_DATA_DIR)" "$(env_get VOICE_PROD_MODELS_DIR)"; do
    if [[ -d $path ]]; then kept "$path"; else mkdir -p "$path" && created "$path"; fi
  done
}

install_service() {
  [[ $(uname -s) == Linux && -d /run/systemd/system ]] || die "--service needs Linux with systemd"
  local docker_bin unit scope=() sudo=() after="docker.service network-online.target" target=multi-user.target
  docker_bin=$(command -v docker)
  # Rootless Docker runs in the user's systemd manager, which has no network-online.target.
  [[ -z ${rootless:-} ]] || { after=docker.service; target=default.target; }
  unit="[Unit]
Description=Vela (Docker Compose)
Requires=docker.service
After=$after
RequiresMountsFor=$dir

[Service]
Type=oneshot
RemainAfterExit=yes
WorkingDirectory=$dir
${DOCKER_HOST:+Environment=DOCKER_HOST=$DOCKER_HOST
}ExecStart=$docker_bin compose up --detach --no-build --remove-orphans
ExecStop=$docker_bin compose down
# Longer than the 30 minute health start period in compose.yaml: web waits for a healthy server.
TimeoutStartSec=40min

[Install]
WantedBy=$target
"
  if [[ -n ${rootless:-} ]]; then
    mkdir -p "$HOME/.config/systemd/user"
    printf '%s' "$unit" > "$HOME/.config/systemd/user/vela.service"
    scope=(--user)
    loginctl enable-linger "$(id -un)" 2>/dev/null \
      || warn "run: sudo loginctl enable-linger $(id -un)  (keeps the service running after logout)"
  else
    (( $(id -u) == 0 )) || sudo=(sudo)
    printf '%s' "$unit" | ${sudo[@]+"${sudo[@]}"} tee /etc/systemd/system/vela.service >/dev/null
  fi
  ${sudo[@]+"${sudo[@]}"} systemctl ${scope[@]+"${scope[@]}"} daemon-reload
  ${sudo[@]+"${sudo[@]}"} systemctl ${scope[@]+"${scope[@]}"} enable ${start:+--now} vela.service
  created "systemd unit vela.service${rootless:+ (user)}"
}

main() {
  local dir=${VELA_DIR:-$HOME/vela} version=${VELA_VERSION:-$default_version}
  local bind="" port="" service="" start=1 rootless="" old_port="" config_changed=""
  while (( $# )); do
    case "$1" in
      --dir) dir=${2:?}; shift 2 ;;
      --version) version=${2:?}; shift 2 ;;
      --bind) bind=${2:?}; shift 2 ;;
      --port) port=${2:?}; shift 2 ;;
      --service) service=1; shift ;;
      --no-start) start=""; shift ;;
      -h | --help) usage; exit 0 ;;
      *) usage >&2; exit 2 ;;
    esac
  done

  check_environment
  [[ -n $version ]] || version=$(latest_version)
  mkdir -p "$dir" 2>/dev/null || die "cannot create $dir; run: sudo mkdir -p $dir && sudo chown $(id -un) $dir"
  [[ -w $dir ]] || die "$dir is not writable by $(id -un)"
  dir=$(cd "$dir" && pwd)
  cd "$dir"
  say "install  Vela $version into $dir"

  mkdir -p docker/mosquitto
  for file in compose.yaml compose.prod.yaml docker/config.prod.example.toml docker/secrets.env.example \
              docker/mosquitto/mosquitto.prod.conf docker/mosquitto/mosquitto.test.conf docker/mosquitto/acl_file; do
    fetch "$file"
  done
  write_env
  check_host
  init_files
  docker compose config --quiet

  if [[ -n $start ]]; then
    docker compose pull
    # Compose does not notice an edited config file, so make it create the server again.
    [[ -z $config_changed ]] || docker compose rm --stop --force server
    say "starting"
    docker compose up --detach --no-build --remove-orphans --wait --wait-timeout 1800
  fi
  [[ -z $service ]] || install_service

  local host
  host=$([[ $bind == 0.0.0.0 ]] && lan_address || echo "$bind")
  cat <<EOF

Vela $version is $([[ -n $start ]] && echo running || echo ready to start) in $dir
  Studio   http://$host:$port
  Devices  ws://$host:$port/voice/v1/

Next:
  1. New install: open Studio now and sign in with password "admin"; it makes you set your own.
     Until then, anyone who can reach that address can do it first.
  2. Download models and add providers in Studio (Models, then Providers).
  3. Check server.public_ws_url in $dir/docker/config.prod.toml.
     After editing: cd $dir && docker compose up -d --force-recreate server
  Logs: cd $dir && docker compose logs -f --tail 100
  Back up $dir/docker/credential-keys.json and $dir/data.
EOF
}

main "$@"
