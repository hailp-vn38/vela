#!/bin/sh
# obscura only listens on loopback unless OBSCURA_CDP_TOKEN is set, and it refuses requests whose
# Host port differs from its own listening port. So obscura keeps 127.0.0.1:$OBSCURA_PORT and socat
# relays the container address on the same port; callers send `Host: localhost:$OBSCURA_PORT`.
# OBSCURA_PORT defaults to 9222; a dev host that publishes several browsers sets one port each.
# OBSCURA_BIND is the container address on the CDP network; set it whenever the container joins
# more than one network, or the relay may listen on the egress network instead.
# If either process exits the container exits, and compose restarts it.
set -eu
port="${OBSCURA_PORT:-9222}"
/usr/local/bin/obscura serve --host 127.0.0.1 --port "$port" --max-connections 8 &
obscura_pid=$!
bind="${OBSCURA_BIND:-$(hostname -i | awk '{print $1}')}"
socat "TCP-LISTEN:${port},bind=${bind},fork,reuseaddr" "TCP:127.0.0.1:${port}" &
socat_pid=$!
trap 'kill "$obscura_pid" "$socat_pid" 2>/dev/null || true' TERM INT
while kill -0 "$obscura_pid" 2>/dev/null && kill -0 "$socat_pid" 2>/dev/null; do
  sleep 1
done
kill "$obscura_pid" "$socat_pid" 2>/dev/null || true
exit 1
