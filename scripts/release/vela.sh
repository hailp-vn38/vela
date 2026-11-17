#!/usr/bin/env bash
# Control script shipped inside the macOS and Linux release packages. Run it from the extracted
# folder: everything (config, secrets, data, models, logs) lives next to it.
# Guide: docs/native-install.md
set -euo pipefail

HOME_DIR=$(cd "$(dirname "$0")" && pwd)
cd "$HOME_DIR"
case $(uname -s) in
  Darwin) OS=darwin; ORT_LIB=libonnxruntime.dylib ;;
  Linux) OS=linux; ORT_LIB=libonnxruntime.so ;;
  *) echo "error: unsupported OS $(uname -s)" >&2; exit 1 ;;
esac
LABEL=${VELA_LABEL:-com.vela.server}   # launchd label (macOS)
UNIT=${VELA_UNIT:-vela-server}         # systemd unit name (Linux)

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
created() { printf 'created  %s\n' "$1"; }
kept() { printf 'kept     %s\n' "$1"; }
random_token() { python3 -c 'import secrets; print(secrets.token_urlsafe(32))'; }

usage() {
  cat <<EOF
Usage: ./vela.sh <command>

  init                  Create config.toml, secrets.env, credential-keys.json, data/ (never overwrites)
  run                   Run the server and the web UI in the foreground (Ctrl-C to stop)
                        Web UI: http://127.0.0.1:\${VELA_WEB_PORT:-8080}; set VELA_WEB_BIND=0.0.0.0 to
                        reach it from other machines, or VELA_WEB=0 to run the server alone
                        (these can go in secrets.env)
  service-install [--daemon]
                        Run in the background and start at login (macOS launchd / Linux systemd);
                        --daemon starts at boot as a system service and needs sudo
  service-uninstall     Remove the service; files stay
  start | stop | restart | status | logs
  check                 Check the folder before starting
  web-config            Print an nginx server block (an alternative to the built-in web UI, e.g. for TLS)
  import-from <folder>  Copy config, secrets, keys, data/ and models/ from an older extracted version

Folder: $HOME_DIR  (version $(cat VERSION 2>/dev/null || echo unknown))
EOF
}

server_port() {
  sed -n 's/^bind = "[^:]*:\([0-9]*\)"$/\1/p' config.toml 2>/dev/null | head -1 | grep . || echo 8000
}

# ---------- setup ----------

cmd_init() {
  umask 077
  if [[ -e config.toml ]]; then
    kept config.toml
  else
    VOICE_TOKEN=$(random_token) JWT_SECRET=$(random_token) ORT_LIB=$ORT_LIB \
      python3 - share/config.prod.example.toml config.toml <<'EOF'
import os, re, sys
text = open(sys.argv[1]).read()
text = text.replace("REPLACE_WITH_VOICE_TOKEN", os.environ["VOICE_TOKEN"])
text = text.replace("REPLACE_WITH_RANDOM_JWT_SECRET_OF_32_CHARS_OR_MORE", os.environ["JWT_SECRET"])
# The web proxy is the public listener; the server stays on loopback.
text = re.sub(r'(?m)^bind = ".*"$', 'bind = "127.0.0.1:8000"', text, count=1)
text = text.replace("/app/runtime/onnxruntime/libonnxruntime.so", "runtime/onnxruntime/" + os.environ["ORT_LIB"])
text = text.replace("/app/data/", "data/")
text = text.replace("/app/docker/", "")
if "credential_keys_file" not in text:
    text += ('\n[deployment]\ncredential_keys_file = "credential-keys.json"\n'
             'speaker_pilot = false\nprofile = "development-noncommercial"\n')
open(sys.argv[2], "w").write(text)
EOF
    created "config.toml (edit provider keys and server.public_ws_url)"
  fi

  if [[ -e secrets.env ]]; then kept secrets.env; else cp share/secrets.env.example secrets.env; created secrets.env; fi

  if [[ -e credential-keys.json ]]; then
    kept credential-keys.json
  else
    python3 - credential-keys.json <<'EOF'
import base64, json, secrets, sys
key = base64.b64encode(secrets.token_bytes(32)).decode()
json.dump({"current_version": 1, "keys": {"1": key}}, open(sys.argv[1], "w"))
EOF
    created "credential-keys.json (back it up: stored credentials cannot be decrypted without it)"
  fi
  chmod 600 config.toml secrets.env credential-keys.json

  umask 022
  local dir
  for dir in data models logs runtime/kokoro-vi; do
    if [[ -d $dir ]]; then kept "$dir/"; else mkdir -p "$dir"; created "$dir/"; fi
  done
  if [[ $OS == darwin ]]; then xattr -dr com.apple.quarantine "$HOME_DIR" 2>/dev/null || true; fi
  say ""
  say "Next: edit config.toml and secrets.env, then ./vela.sh run (or ./vela.sh service-install)"
}

cmd_import_from() {
  local old=${1:?folder required}
  old=$(cd "$old" && pwd)
  [[ $old != "$HOME_DIR" ]] || die "that is this folder"
  [[ -f $old/config.toml ]] || die "$old has no config.toml"
  local f
  for f in config.toml secrets.env credential-keys.json; do
    if [[ -e $f ]]; then kept "$f"; else cp -p "$old/$f" "$f"; created "$f (from $old)"; fi
  done
  for f in data models runtime/kokoro-vi; do
    [[ -d $old/$f ]] || continue
    if [[ -d $f && -n $(ls -A "$f") ]]; then kept "$f/"; else mkdir -p "$(dirname "$f")"; rm -rf "$f"; cp -Rp "$old/$f" "$f"; created "$f/ (from $old)"; fi
  done
  mkdir -p logs
  say "Stop the old version before starting this one; both use port $(server_port)."
}

# ---------- run ----------

load_env() {
  [[ -f config.toml ]] || die "run ./vela.sh init first"
  set -a
  # shellcheck disable=SC1091
  . ./secrets.env
  set +a
  export VELA_CONFIG="$HOME_DIR/config.toml"
}

lan_ip() {
  if [[ $OS == darwin ]]; then ipconfig getifaddr en0 2>/dev/null || ipconfig getifaddr en1 2>/dev/null || true
  else hostname -I 2>/dev/null | awk '{print $1}' || true; fi
}

web_bind() { echo "${VELA_WEB_BIND:-127.0.0.1}"; }
web_port() { echo "${VELA_WEB_PORT:-8080}"; }

print_addresses() {
  local sp wp host ws_url
  sp=$(server_port); wp=$(web_port)
  host=$(web_bind); [[ $host == 0.0.0.0 ]] && host=127.0.0.1
  ws_url=$(sed -n 's/^public_ws_url = "\(.*\)"$/\1/p' config.toml | head -1)
  say "Vela $(cat VERSION 2>/dev/null || echo unknown)"
  if [[ $WEB_ON == 1 ]]; then
    say "  Web UI     http://$host:$wp"
    if [[ $(web_bind) == 0.0.0.0 ]] && [[ -n $(lan_ip) ]]; then say "             http://$(lan_ip):$wp  (LAN)"; fi
  fi
  say "  Server     http://127.0.0.1:$sp  (API, health and ready; opens after provider models are ready)"
  [[ -n $ws_url ]] && say "  Voice WS   $ws_url  (public_ws_url in config.toml, used by devices)"
  say ""
}

cmd_run() {
  load_env
  WEB_ON=0
  local web_pid="" watcher="" srv=""
  if [[ ${VELA_WEB:-1} != 0 ]]; then
    if command -v python3 >/dev/null; then WEB_ON=1; else say "warning  python3 not found; the web UI is off"; fi
  fi
  print_addresses
  cleanup() {
    [[ -n $watcher ]] && kill "$watcher" 2>/dev/null || true
    [[ -n $web_pid ]] && kill "$web_pid" 2>/dev/null || true
  }
  trap cleanup EXIT
  if [[ $WEB_ON == 1 ]]; then
    VELA_WEB_ROOT="$HOME_DIR/web" VELA_WEB_BIND=$(web_bind) VELA_WEB_PORT=$(web_port) VELA_SERVER_PORT=$(server_port) \
      python3 "$HOME_DIR/share/web-proxy.py" &
    web_pid=$!
    sleep 1
    kill -0 "$web_pid" 2>/dev/null || { say "warning  the web UI did not start (is port $(web_port) in use? set VELA_WEB_PORT)"; web_pid=""; }
  fi
  ./bin/vela-server "$@" &
  srv=$!
  # The server drains its sessions on SIGTERM; forward both signals to it and wait for it to finish.
  trap 'kill -TERM "$srv" 2>/dev/null || true' INT TERM
  (
    until curl --silent --fail --max-time 2 "http://127.0.0.1:$(server_port)/health" >/dev/null 2>&1; do sleep 2; done
    say "Server is up: http://127.0.0.1:$(server_port)"
  ) &
  watcher=$!
  local rc=0
  wait "$srv" || rc=$?
  while kill -0 "$srv" 2>/dev/null; do wait "$srv" || rc=$?; done
  exit "$rc"
}

# ---------- service: launchd (macOS) ----------

darwin_daemon() { [[ -f /Library/LaunchDaemons/$LABEL.plist ]]; }
darwin_plist() { if darwin_daemon; then echo "/Library/LaunchDaemons/$LABEL.plist"; else echo "$HOME/Library/LaunchAgents/$LABEL.plist"; fi; }
darwin_domain() { if darwin_daemon; then echo system; else echo "gui/$(id -u)"; fi; }
darwin_ctl() { if darwin_daemon; then sudo launchctl "$@"; else launchctl "$@"; fi; }
darwin_loaded() { launchctl print "$(darwin_domain)/$LABEL" >/dev/null 2>&1; }
darwin_installed() { [[ -f $(darwin_plist) ]]; }

darwin_service_install() {
  local daemon=false path user_key=""
  [[ ${1:-} == --daemon ]] && daemon=true
  if darwin_installed; then
    local existing
    existing=$(plutil -extract WorkingDirectory raw "$(darwin_plist)" 2>/dev/null || true)
    [[ $existing == "$HOME_DIR" ]] || die "$LABEL already points to $existing; run service-uninstall there first"
  fi
  if $daemon; then
    path="/Library/LaunchDaemons/$LABEL.plist"
    user_key="<key>UserName</key><string>$(id -un)</string>"
  else
    path="$HOME/Library/LaunchAgents/$LABEL.plist"
    mkdir -p "$(dirname "$path")"
  fi
  local tmp
  tmp=$(mktemp)
  cat > "$tmp" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key><array><string>$HOME_DIR/vela.sh</string><string>run</string></array>
  <key>WorkingDirectory</key><string>$HOME_DIR</string>
  $user_key
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>ThrottleInterval</key><integer>10</integer>
  <key>ProcessType</key><string>Interactive</string>
  <key>ExitTimeOut</key><integer>30</integer>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>$HOME_DIR/data/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin</string></dict>
  <key>StandardOutPath</key><string>$HOME_DIR/logs/server.log</string>
  <key>StandardErrorPath</key><string>$HOME_DIR/logs/server.err.log</string>
</dict>
</plist>
EOF
  plutil -lint "$tmp" >/dev/null
  if $daemon; then sudo install -m 644 -o root -g wheel "$tmp" "$path"; else install -m 644 "$tmp" "$path"; fi
  rm -f "$tmp"
  darwin_loaded && darwin_ctl bootout "$(darwin_domain)/$LABEL" 2>/dev/null || true
  darwin_ctl bootstrap "$(darwin_domain)" "$path"
  say "installed $path; the server starts now and at every $($daemon && echo boot || echo login)"
}

darwin_service_uninstall() {
  local path
  path=$(darwin_plist)
  darwin_ctl bootout "$(darwin_domain)/$LABEL" 2>/dev/null || true
  if darwin_daemon; then sudo rm -f "$path"; else rm -f "$path"; fi
  say "removed $path (files stay in $HOME_DIR)"
}

darwin_start() { if darwin_loaded; then darwin_ctl kickstart "$(darwin_domain)/$LABEL"; else darwin_ctl bootstrap "$(darwin_domain)" "$(darwin_plist)"; fi; }
# bootout stops it despite KeepAlive; start loads it again.
darwin_stop() { darwin_ctl bootout "$(darwin_domain)/$LABEL" 2>/dev/null || true; }
darwin_restart() { if darwin_loaded; then darwin_ctl kickstart -k "$(darwin_domain)/$LABEL"; else darwin_start; fi; }
darwin_status() {
  if darwin_installed && darwin_loaded; then
    launchctl print "$(darwin_domain)/$LABEL" | grep -E '^\s+(state|pid|last exit code) =' | sed 's/^[[:space:]]*/service  /'
  else
    say "service  not loaded"
  fi
}

# ---------- service: systemd (Linux) ----------

linux_system_unit() { echo "/etc/systemd/system/$UNIT.service"; }
linux_user_unit() { echo "$HOME/.config/systemd/user/$UNIT.service"; }
linux_daemon() { [[ -f $(linux_system_unit) ]]; }
linux_unit_path() { if linux_daemon; then linux_system_unit; else linux_user_unit; fi; }
linux_ctl() { if linux_daemon; then sudo systemctl "$@"; else systemctl --user "$@"; fi; }
linux_installed() { [[ -f $(linux_unit_path) ]]; }

linux_service_install() {
  command -v systemctl >/dev/null || die "systemd is required for service-install; use ./vela.sh run instead"
  local daemon=false path wanted
  [[ ${1:-} == --daemon ]] && daemon=true
  if linux_installed; then
    local existing
    existing=$(sed -n 's/^WorkingDirectory=//p' "$(linux_unit_path)" | head -1)
    [[ $existing == "$HOME_DIR" ]] || die "$UNIT already points to $existing; run service-uninstall there first"
  fi
  if $daemon; then path=$(linux_system_unit); wanted=multi-user.target; else path=$(linux_user_unit); wanted=default.target; mkdir -p "$(dirname "$path")"; fi
  local tmp
  tmp=$(mktemp)
  cat > "$tmp" <<EOF
[Unit]
Description=Vela Voice Agent server
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
$($daemon && echo "User=$(id -un)")
WorkingDirectory=$HOME_DIR
ExecStart=$HOME_DIR/vela.sh run
Restart=always
RestartSec=10
TimeoutStopSec=30
Environment=PATH=$HOME_DIR/data/bin:/usr/local/bin:/usr/bin:/bin
StandardOutput=append:$HOME_DIR/logs/server.log
StandardError=append:$HOME_DIR/logs/server.err.log

[Install]
WantedBy=$wanted
EOF
  if $daemon; then sudo install -m 644 -o root -g root "$tmp" "$path"; else install -m 644 "$tmp" "$path"; fi
  rm -f "$tmp"
  linux_ctl daemon-reload
  linux_ctl enable --now "$UNIT.service"
  if ! $daemon; then
    # A user service stops at logout unless lingering is on; lingering also starts it at boot.
    loginctl enable-linger "$(id -un)" 2>/dev/null || say "note: could not enable lingering; run: sudo loginctl enable-linger $(id -un)"
  fi
  say "installed $path; the server starts now and at every $($daemon && echo boot || echo login)"
}

linux_service_uninstall() {
  local path
  path=$(linux_unit_path)
  linux_ctl disable --now "$UNIT.service" 2>/dev/null || true
  if linux_daemon; then sudo rm -f "$path"; else rm -f "$path"; fi
  linux_ctl daemon-reload 2>/dev/null || true
  say "removed $path (files stay in $HOME_DIR)"
}

linux_start() { linux_ctl start "$UNIT.service"; }
linux_stop() { linux_ctl stop "$UNIT.service"; }
linux_restart() { linux_ctl restart "$UNIT.service"; }
linux_status() {
  if linux_installed; then
    linux_ctl show "$UNIT.service" -p ActiveState -p SubState -p MainPID | sed 's/^/service  /'
  else
    say "service  not installed"
  fi
}

# ---------- service commands ----------

require_service() { "${OS}_installed" || die "service not installed; run ./vela.sh service-install"; }
cmd_service_install() { [[ -f config.toml ]] || die "run ./vela.sh init first"; mkdir -p logs; "${OS}_service_install" "$@"; }
cmd_service_uninstall() { require_service; "${OS}_service_uninstall"; }
cmd_start() { require_service; "${OS}_start"; }
cmd_stop() { require_service; "${OS}_stop"; say "stopped"; }
cmd_restart() { require_service; "${OS}_restart"; }

cmd_status() {
  printf 'folder   %s\nversion  %s\n' "$HOME_DIR" "$(cat VERSION 2>/dev/null || echo unknown)"
  "${OS}_status"
  local port
  port=$(server_port)
  printf 'health   %s\n' "$(curl --silent --max-time 2 "http://127.0.0.1:$port/health" || echo unreachable)"
  printf 'ready    %s\n' "$(curl --silent --max-time 2 "http://127.0.0.1:$port/ready" || echo unreachable)"
  local wp
  wp=$(set -a; . ./secrets.env 2>/dev/null; echo "${VELA_WEB_PORT:-8080}")
  if curl --silent --max-time 2 -o /dev/null "http://127.0.0.1:$wp/"; then printf 'web      http://127.0.0.1:%s\n' "$wp"; else printf 'web      not reachable on port %s\n' "$wp"; fi
}

cmd_logs() { tail -n 100 -F logs/server.log logs/server.err.log; }

cmd_check() {
  local f mode
  for f in config.toml secrets.env credential-keys.json; do
    [[ -e $f ]] || die "missing $f; run ./vela.sh init"
    if [[ $OS == darwin ]]; then mode=$(stat -f %Lp "$f"); else mode=$(stat -c %a "$f"); fi
    [[ $mode == 600 ]] || say "warning  $f is not mode 600"
  done
  [[ -x bin/vela-server ]] || die "bin/vela-server missing"
  [[ -f runtime/onnxruntime/$ORT_LIB ]] || die "ONNX Runtime missing"
  if grep -nE '^[^#]*REPLACE_WITH' config.toml >/dev/null; then
    say "warning  config.toml still has REPLACE_WITH placeholders:"
    grep -nE '^[^#]*REPLACE_WITH' config.toml | cut -d= -f1 | sed 's/^/           /'
  fi
  say "ok"
}

cmd_web_config() {
  local port web_port=${VELA_WEB_PORT:-8080}
  port=$(server_port)
  sed -e "s|@WEB_PORT@|$web_port|g" -e "s|@SERVER@|127.0.0.1:$port|g" -e "s|@ROOT@|$HOME_DIR/web|g" -e "s|@LOGS@|$HOME_DIR/logs|g" share/nginx.conf.template
}

command=${1:-}
[[ $# -gt 0 ]] && shift
case $command in
  init) cmd_init ;;
  import-from) cmd_import_from "$@" ;;
  run) cmd_run "$@" ;;
  service-install) cmd_service_install "$@" ;;
  service-uninstall) cmd_service_uninstall ;;
  start) cmd_start ;;
  stop) cmd_stop ;;
  restart) cmd_restart ;;
  status) cmd_status ;;
  logs) cmd_logs ;;
  check) cmd_check ;;
  web-config) cmd_web_config ;;
  -h|--help|help|"") usage ;;
  *) usage >&2; exit 2 ;;
esac
