# ADR 0150 — Device Presence qua Presence Beat

Status: Accepted, 2026-11-16.
Amends: [ADR 0145](0145-device-push-channel-mqtt-wake-signal.md), specifically its decision that a Device cannot publish to any topic and its exclusion of MQTT device-to-server messages.
Amended by: [ADR 0151](0151-device-push-static-broker-credentials.md), which partially supersedes its broker ACL decision for Presence Beat topics.
Extends: [ADR 0020](0020-transport-idle-activity.md).
Spec: [device-presence](../../.scratch/device-presence/spec.md).

## Context

`devices.enabled` is Device Admission, not a connection observation. A physical Device normally has no Voice Session while it waits on the Device Push Channel, so the current Admin data cannot distinguish a ready Device from one that has lost its network. WebSocket activity alone cannot represent the idle state.

## Decisions

- The server owns one **Device Presence** value: `in_session`, `reachable`, `offline`, or `unknown`. A registered Voice Session has priority. A recent liveness lease reports `reachable`; after the lease expires, a Device with a prior Presence Beat reports `offline` only while the Device Push source is usable. All other cases report `unknown`.
- A Device sends a small `Presence Beat` on `vela/v1/devices/{device_key}/presence`, with payload `{"v":1,"type":"beat"}` and QoS 0. Before intentionally disconnecting to open a Voice Session, it may send `{"v":1,"type":"paused"}` with QoS 1. The topic is not retained. Server receipt time is authoritative.
- The liveness window is 2.5 times the configured beat interval. A missing Device Push configuration, disconnected broker, server startup, or broker recovery grace period suppresses `offline`; server startup and broker recovery each allow one liveness window for fresh beats to resume.
- Device Presence is a server-owned module. `ActiveDeviceSessions` remains the routing registry and reports session open/close signals. OTA reports a signal for admitted Devices. MQTT ingest, when enabled, supplies `beat`, `paused`, and broker availability signals.
- `devices.last_seen_at` stores the latest persisted server receipt time in Unix milliseconds. The existing nullable column is reused; `devices.last_beat_at` is added for the most recent persisted beat. Writes are throttled per Device, except session close, and do not change Device revision or create audit entries. Both timestamps travel through backup and import.
- A Device may publish only to its own presence topic. Its existing read/subscribe permission remains limited to its own `signal` topic, and it still cannot publish to `signal`. The server service account may subscribe/read the presence wildcard, while its publish permission remains limited to `signal` topics.
- Web Assistant Device Presence is only `in_session` or `unknown`. Direct Speech continues to require the active session capability. Presence does not change Reminder scheduling or Wake Signal ordering.

## Consequences

- Device Presence is a connection observation, not an admission decision or a replacement for WebSocket transport activity. The Admin UI reads it on page load/refresh; it does not add a live stream.
- `last_seen_at` can lag the most recent signal by up to the persistence interval if the process stops before the next write. The most recent in-process receipt still drives the current response.
- A server restart or broker outage may temporarily show `unknown` while the source recovers; this avoids treating a server-side outage as every Device being offline.
- MQTT now carries a minimal Device-to-server presence signal in addition to server-to-Device Wake Signals. It carries no private content and does not use Last Will.
