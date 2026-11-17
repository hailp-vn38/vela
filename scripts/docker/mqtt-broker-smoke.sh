#!/usr/bin/env bash
# Smoke test the static-password and ACL Mosquitto configuration against a real broker.
# Not part of the default test suite: scripts/agent-test.sh run -- scripts/docker/mqtt-broker-smoke.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

broker_image=${VELA_MOSQUITTO_IMAGE:-eclipse-mosquitto:2.0.22}
suffix=$$
network=vela-mqtt-smoke-$suffix
broker=vela-mqtt-smoke-broker-$suffix
smoke_dir=$(mktemp -d "$PWD/docker/mosquitto/.smoke.XXXXXX")
service_password="smoke-service-$suffix"
client_password="smoke-client-$suffix"
client_topic=vela/v1/devices/0123456789abcdef0123456789abcdef/signal
other_topic=vela/v1/devices/abcdef0123456789abcdef0123456789/signal
forbidden_signal_topic=vela/v1/devices/fedcba9876543210fedcba9876543210/signal
presence_topic=vela/v1/devices/0123456789abcdef0123456789abcdef/presence
other_presence_topic=vela/v1/devices/abcdef0123456789abcdef0123456789/presence
payload='{"v":1,"type":"wake","id":"smoke","at":4102358400000,"expires_at":4102444800000}'
failures=0

cleanup() {
  docker rm -f "$broker" >/dev/null 2>&1 || true
  docker network rm "$network" >/dev/null 2>&1 || true
  rm -rf "$smoke_dir"
}
trap cleanup EXIT

check() { # check <description> <expected 0|1 = condition result>
  if [[ $2 == 0 ]]; then echo "PASS  $1"; else echo "FAIL  $1"; failures=$((failures + 1)); fi
}
client() { docker exec "$broker" "$@"; }

cp docker/mosquitto/acl_file "$smoke_dir/acl_file"
cp docker/mosquitto/mosquitto.test.conf "$smoke_dir/mosquitto.conf"

# Use the bundled mosquitto_passwd utility; only the generated password hashes are stored.
printf '%s\n%s\n' "$service_password" "$service_password" \
  | docker run --rm -i --user 0:0 --entrypoint mosquitto_passwd \
      -v "$smoke_dir:/mosquitto/config" "$broker_image" \
      -c /mosquitto/config/password_file vela-server
printf '%s\n%s\n' "$client_password" "$client_password" \
  | docker run --rm -i --user 0:0 --entrypoint mosquitto_passwd \
      -v "$smoke_dir:/mosquitto/config" "$broker_image" \
      /mosquitto/config/password_file vela-device
chmod 644 "$smoke_dir/password_file"

docker network create "$network" >/dev/null
docker run -d --name "$broker" --network "$network" \
  -v "$smoke_dir:/mosquitto/config:ro" \
  "$broker_image" mosquitto -c /mosquitto/config/mosquitto.conf >/dev/null

ready=1
for _ in $(seq 1 30); do
  if client mosquitto_pub -u vela-server -P "$service_password" -t "$client_topic" -m ready -q 1 >/dev/null 2>&1; then
    ready=0
    break
  fi
  sleep 1
done
check "broker accepts the configured service login" "$ready"
[[ $ready == 0 ]] || { docker logs "$broker" 2>&1 | tail -20; exit 1; }

# Anonymous clients and invalid passwords must be refused.
client mosquitto_pub -t "$client_topic" -m x -q 1 >/dev/null 2>&1 && rc=1 || rc=0
check "anonymous client is refused" "$rc"
client mosquitto_sub -u vela-device -P wrong -t "$client_topic" -W 3 -C 1 >/dev/null 2>&1 && rc=1 || rc=0
check "wrong password is refused" "$rc"

# Broker Service Login can publish Wake Signals, while Push Client Login receives them.
client mosquitto_pub -u vela-server -P "$service_password" -t "$client_topic" -m "$payload" -q 1 -r >/dev/null 2>&1 && rc=0 || rc=1
check "service login publishes a retained Wake Signal" "$rc"
for attempt in first reconnect; do
  received=$(client mosquitto_sub -u vela-device -P "$client_password" -i vela-device-test \
    -t "$client_topic" -q 1 -W 5 -C 1 2>/dev/null || true)
  [[ $received == "$payload" ]] && rc=0 || rc=1
  check "client login receives the retained signal ($attempt connection)" "$rc"
done

# Mosquitto may acknowledge a denied QoS 1 publish, so check that a subscriber never receives it.
client mosquitto_sub -u vela-device -P "$client_password" -t "$forbidden_signal_topic" -q 1 -W 4 -C 1 \
  >"$smoke_dir/forged-signal.txt" 2>/dev/null &
signal_listener=$!
sleep 1
client mosquitto_pub -u vela-device -P "$client_password" -t "$forbidden_signal_topic" -m forged -q 1 >/dev/null 2>&1 || true
wait "$signal_listener" || true
grep -q forged "$smoke_dir/forged-signal.txt" && rc=1 || rc=0
check "client login cannot publish Wake Signals" "$rc"

client mosquitto_pub -u vela-server -P "$service_password" -t "$other_topic" -m "$payload" -q 1 -r >/dev/null 2>&1 || true
received=$(client mosquitto_sub -u vela-device -P "$client_password" -t "$other_topic" -q 1 -W 5 -C 1 2>/dev/null || true)
[[ $received == "$payload" ]] && rc=0 || rc=1
check "client login can read another Device's Wake Signal under the wildcard ACL" "$rc"

# ACLs are role-based wildcards: clients can read signals and write any Presence Beat topic;
# the service can read beats but cannot read signals or write beats.
client mosquitto_sub -u vela-server -P "$service_password" -t "$presence_topic" -q 0 -W 5 -C 1 \
  >"$smoke_dir/presence.txt" 2>/dev/null &
presence_listener=$!
sleep 1
client mosquitto_pub -u vela-device -P "$client_password" -t "$presence_topic" -m beat -q 0 >/dev/null 2>&1 || true
wait "$presence_listener" || true
grep -qx beat "$smoke_dir/presence.txt" && rc=0 || rc=1
check "client login publishes a Presence Beat" "$rc"
client mosquitto_sub -u vela-server -P "$service_password" -t "$other_presence_topic" -q 0 -W 5 -C 1 \
  >"$smoke_dir/other-presence.txt" 2>/dev/null &
other_presence_listener=$!
sleep 1
client mosquitto_pub -u vela-device -P "$client_password" -t "$other_presence_topic" -m other-beat -q 0 >/dev/null 2>&1 || true
wait "$other_presence_listener" || true
grep -qx other-beat "$smoke_dir/other-presence.txt" && rc=0 || rc=1
check "client login can publish another Device's Presence topic under the wildcard ACL" "$rc"

client mosquitto_sub -u vela-device -P "$client_password" -t "$presence_topic" -W 3 -C 1 >/dev/null 2>&1 && rc=1 || rc=0
check "client login cannot read Presence Beat topics" "$rc"
client mosquitto_sub -u vela-server -P "$service_password" -t "$client_topic" -W 3 -C 1 >/dev/null 2>&1 && rc=1 || rc=0
check "service login cannot subscribe to Wake Signal topics" "$rc"
client mosquitto_sub -u vela-server -P "$service_password" -t "$other_presence_topic" -q 0 -W 4 -C 1 \
  >"$smoke_dir/forged-presence.txt" 2>/dev/null &
service_presence_listener=$!
sleep 1
client mosquitto_pub -u vela-server -P "$service_password" -t "$other_presence_topic" -m forged -q 0 >/dev/null 2>&1 || true
wait "$service_presence_listener" || true
grep -q forged "$smoke_dir/forged-presence.txt" && rc=1 || rc=0
check "service login cannot publish Presence Beats" "$rc"

if (( failures )); then echo "$failures check(s) failed"; docker logs "$broker" 2>&1 | tail -20; exit 1; fi
echo "mqtt broker smoke: all checks passed"
