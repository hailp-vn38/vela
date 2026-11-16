# Device Presence in the Admin API

`GET /api/admin/devices` and `GET /api/admin/devices/{device_id}` return a `presence` object for each Device:

```json
{
  "presence": {
    "state": "reachable",
    "last_seen_at": 1794806400000
  }
}
```

`state` is one of `in_session`, `reachable`, `offline`, or `unknown`. `last_seen_at` is the latest server receipt time known to the running process in Unix milliseconds, or `null` when the server has not received a Device signal. Persistence is rate-limited, so after a server restart the value can lag the last signal by up to five minutes.

On the Device detail response, `ws_online` is retained for compatibility and equals `presence.state == "in_session"`. `direct_tts_supported` remains based on the current Voice Session capabilities. Device Admission remains the `enabled` field and is independent of presence.
