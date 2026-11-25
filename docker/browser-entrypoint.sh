#!/bin/sh
# obscura only listens on loopback unless OBSCURA_CDP_TOKEN is set, and it refuses requests whose
# Host port differs from its own listening port. So obscura keeps 127.0.0.1:9222 and socat relays
# the container address on the same port 9222; callers send `Host: localhost:9222`.
# If either process exits the container exits, and compose restarts it.
set -eu
/usr/local/bin/obscura serve --host 127.0.0.1 --port 9222 --max-connections 8 &
obscura_pid=$!
container_ip="$(hostname -i | awk '{print $1}')"
socat "TCP-LISTEN:9222,bind=${container_ip},fork,reuseaddr" TCP:127.0.0.1:9222 &
socat_pid=$!
trap 'kill "$obscura_pid" "$socat_pid" 2>/dev/null || true' TERM INT
while kill -0 "$obscura_pid" 2>/dev/null && kill -0 "$socat_pid" 2>/dev/null; do
  sleep 1
done
kill "$obscura_pid" "$socat_pid" 2>/dev/null || true
exit 1
