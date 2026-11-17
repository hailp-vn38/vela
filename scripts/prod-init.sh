#!/usr/bin/env bash
# Prepare a fresh checkout for `./scripts/compose.sh prod up`.
# Creates only missing files, so it is safe to run again; existing secrets are never replaced.
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
  cat <<'EOF'
Usage: ./scripts/prod-init.sh [--registry NAMESPACE] [--tag TAG]

  --registry NAMESPACE  Use pulled images NAMESPACE/vela-server and NAMESPACE/vela-web
                        (written to .env). Omit to build images locally.
  --tag TAG             Image tag for --registry (default: latest)

Creates when missing: docker/config.prod.toml (random tokens), docker/secrets.env,
docker/mosquitto/password_file, docker/credential-keys.json (random AES-256 key),
runtime/kokoro-vi, and the data/models directories from VOICE_PROD_DATA_DIR / VOICE_PROD_MODELS_DIR.
EOF
}

registry="" tag=latest
while (( $# )); do
  case "$1" in
    --registry) registry=${2:?}; shift 2 ;;
    --tag) tag=${2:?}; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done

random_token() { python3 -c 'import secrets; print(secrets.token_urlsafe(32))'; }
created() { printf 'created  %s\n' "$1"; }
kept() { printf 'kept     %s\n' "$1"; }

umask 077

config=docker/config.prod.toml
if [[ -e $config ]]; then
  kept "$config"
else
  VOICE_TOKEN=$(random_token) JWT_SECRET=$(random_token) python3 - "$config" <<'EOF'
import os, sys
text = open("docker/config.prod.example.toml").read()
text = text.replace("REPLACE_WITH_VOICE_TOKEN", os.environ["VOICE_TOKEN"])
text = text.replace("REPLACE_WITH_RANDOM_JWT_SECRET_OF_32_CHARS_OR_MORE", os.environ["JWT_SECRET"])
open(sys.argv[1], "w").write(text)
EOF
  created "$config (edit provider keys and public_ws_url)"
fi

if [[ -e docker/secrets.env ]]; then
  kept docker/secrets.env
else
  cp docker/secrets.env.example docker/secrets.env
  created docker/secrets.env
fi

# Fill in the two broker passwords once; preserve non-empty operator-managed values.
python3 - docker/secrets.env <<'EOF'
from pathlib import Path
import secrets
import sys

path = Path(sys.argv[1])
lines = path.read_text().splitlines()
for name in ("VOICE_DEVICE_PUSH_BROKER_PASSWORD", "VOICE_DEVICE_PUSH_CLIENT_PASSWORD"):
    active = next((i for i, line in enumerate(lines) if line.startswith(name + "=")), None)
    if active is not None and lines[active].partition("=")[2]:
        continue
    value = secrets.token_urlsafe(32)
    if active is not None:
        lines[active] = f"{name}={value}"
        continue
    commented = next((i for i, line in enumerate(lines)
                      if line.lstrip().removeprefix("# ").startswith(name + "=")), None)
    if commented is not None:
        lines[commented] = f"{name}={value}"
    else:
        lines.append(f"{name}={value}")
path.write_text("\n".join(lines) + "\n")
EOF

# Create Mosquitto's hashed password database once. Passwords are piped to mosquitto_passwd so
# they do not appear in the command line; only password hashes remain in the mounted file.
password_file=docker/mosquitto/password_file
if [[ -e $password_file ]]; then
  kept "$password_file"
else
  temp_password_file="$password_file.tmp.$$"
  trap 'rm -f "$temp_password_file"' EXIT
  broker_password=$(sed -n 's/^VOICE_DEVICE_PUSH_BROKER_PASSWORD=//p' docker/secrets.env | head -n 1)
  client_password=$(sed -n 's/^VOICE_DEVICE_PUSH_CLIENT_PASSWORD=//p' docker/secrets.env | head -n 1)
  mosquitto_image=${VELA_MOSQUITTO_IMAGE:-eclipse-mosquitto:2.0.22}
  printf '%s\n%s\n' "$broker_password" "$broker_password" \
    | docker run --rm -i --user 0:0 --entrypoint mosquitto_passwd \
        -v "$PWD/docker/mosquitto:/mosquitto/config" "$mosquitto_image" \
        -c "/mosquitto/config/$(basename "$temp_password_file")" vela-server
  printf '%s\n%s\n' "$client_password" "$client_password" \
    | docker run --rm -i --user 0:0 --entrypoint mosquitto_passwd \
        -v "$PWD/docker/mosquitto:/mosquitto/config" "$mosquitto_image" \
        "/mosquitto/config/$(basename "$temp_password_file")" vela-device
  chmod 644 "$temp_password_file"
  mv "$temp_password_file" "$password_file"
  trap - EXIT
  created "$password_file (hashed broker credentials)"
fi

keys=docker/credential-keys.json
if [[ -e $keys ]]; then
  kept "$keys"
else
  python3 - "$keys" <<'EOF'
import base64, json, secrets, sys
key = base64.b64encode(secrets.token_bytes(32)).decode()
json.dump({"current_version": 1, "keys": {"1": key}}, open(sys.argv[1], "w"))
EOF
  created "$keys (back it up: stored credentials cannot be decrypted without it)"
fi

# Rootless Docker reads bind mounts as the host user; keep them readable to that user only.
chmod 600 "$config" docker/secrets.env "$keys"

umask 022
# Kokoro is optional; the mount only needs the directory to exist.
if [[ ! -d runtime/kokoro-vi ]]; then
  mkdir -p runtime/kokoro-vi
  created runtime/kokoro-vi
fi

for dir in "${VOICE_PROD_DATA_DIR:-/mnt/storage/ai-agent-voice/docker/prod/data}" \
           "${VOICE_PROD_MODELS_DIR:-/mnt/storage/ai-agent-voice/docker/prod/models}"; do
  if [[ -d $dir ]]; then
    kept "$dir"
  elif mkdir -p "$dir" 2>/dev/null; then
    created "$dir"
  else
    printf 'warning  cannot create %s; create it (writable by you) or set VOICE_PROD_*_DIR in .env\n' "$dir" >&2
  fi
done

if [[ -n $registry ]]; then
  touch .env
  for pair in "VELA_SERVER_IMAGE=$registry/vela-server:$tag" "VELA_WEB_IMAGE=$registry/vela-web:$tag"; do
    name=${pair%%=*}
    if grep -q "^$name=" .env; then
      sed -i.bak "s|^$name=.*|$pair|" .env && rm -f .env.bak
    else
      printf '%s\n' "$pair" >> .env
    fi
  done
  created ".env images from $registry (tag $tag)"
fi

cat <<EOF

Next:
  1. Edit $config: provider API keys, server.public_ws_url (address devices use).
EOF
if [[ -n $registry ]]; then
  echo "  2. docker login (private images), then ./scripts/compose.sh prod pull"
else
  echo "  2. ./scripts/compose.sh prod build"
fi
echo "  3. ./scripts/compose.sh prod up"
