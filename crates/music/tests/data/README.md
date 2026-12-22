# Decoder fixtures

All four fixtures are synthetic mono sine material encoded as stereo and total
under 200 KB. Regenerate from the repository root with:

```sh
ffmpeg -hide_banner -loglevel error -f lavfi -i 'sine=frequency=440:sample_rate=48000:duration=2' -ac 2 -c:a libopus -b:a 32k -application audio -frame_duration 20 -metadata title=fixture -y crates/music/tests/data/opus.webm
ffmpeg -hide_banner -loglevel error -f lavfi -i 'sine=frequency=440:sample_rate=48000:duration=2' -ac 2 -c:a aac -b:a 48k -movflags +faststart -y crates/music/tests/data/aac.m4a
ffmpeg -hide_banner -loglevel error -f lavfi -i 'sine=frequency=440:sample_rate=44100:duration=1.0216780045351473' -ac 2 -c:a aac -b:a 48k -f adts -y /tmp/music-seg-0.aac
ffmpeg -hide_banner -loglevel error -f lavfi -i 'sine=frequency=440:sample_rate=44100:duration=1.0216780045351473' -ac 2 -c:a aac -b:a 48k -f adts -y /tmp/music-seg-1.aac
```

The HLS fixtures prepend an ID3v2.4 `PRIV` tag with the Apple transport-stream
timestamp owner (90 kHz ticks 0 and 90000) to the corresponding ADTS output.
This Python snippet completes the last two commands:

```python
from pathlib import Path

out = Path("crates/music/tests/data")
owner = b"com.apple.streaming.transportStreamTimestamp\0"

def syncsafe(value):
    return bytes([(value >> 21) & 0x7f, (value >> 14) & 0x7f,
                  (value >> 7) & 0x7f, value & 0x7f])

for index, timestamp in enumerate((0, 94040)):
    data = owner + timestamp.to_bytes(8, "big")
    frame = b"PRIV" + syncsafe(len(data)) + b"\0\0" + data
    tag = b"ID3\x04\0\0" + syncsafe(len(frame)) + frame
    raw = Path(f"/tmp/music-seg-{index}.aac").read_bytes()
    (out / f"segment-{index}.aac").write_bytes(tag + raw)
```
