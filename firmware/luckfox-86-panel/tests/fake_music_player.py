#!/usr/bin/env python3
"""music-player giả: cùng giao thức, không cần mạng. Tiếng là toàn số 1000; bài tên "ngan" chỉ dài 0,2 giây, "hong" không phát được,
"dut" đứt mạng ở lần mở đầu tiên, "matmang" lần nào cũng đứt, "chan" bị từ chối. "nang" không có lời, "thuan" có lời không mốc, "hoiloi" hỏi lời thì hỏng. Lệnh explore hỏng khi có VELA_FAKE_OFFLINE."""
import json
import os
import select
import sys

if sys.argv[1] == "--picture":
    if os.path.exists(os.path.join(os.environ["HOME"], "offline")):
        sys.exit(1)
    with open(sys.argv[3], "wb") as f:
        f.write(bytes([7, 8, 9]) * (720 * 720))
    sys.exit()

RATE = 48000
track, left, paused, seq, position, tries = None, 0, False, 0, 0, 0


def emit(event, **rest):
    sys.stderr.write(json.dumps({"event": event, **rest}, ensure_ascii=False) + "\n")
    sys.stderr.flush()


def cover(name):
    """Bìa một màu: byte đầu của mỗi điểm là độ dài tên bài."""
    path = os.path.join(sys.argv[1], "cover.raw")
    os.makedirs(sys.argv[1], exist_ok=True)
    with open(path, "wb") as f:
        f.write(bytes([len(name), 0, 0, 255]) * (292 * 292))
    emit("cover", id=name, path=path)


def song(name):
    return {"id": name, "title": "Bài " + name, "artist": "Ca sĩ", "seconds": 200}


def shelf(kind, name, **more):
    return {"kind": kind, "id": name, "title": "Tên " + name, "subtitle": "Phụ", "art": None, "color": 0x123456, **more}


def handle(c):
    global track, left, paused, seq, position, tries
    cmd = c["cmd"]
    if cmd == "search":
        q = c["query"]
        if q == "mat mang":
            emit("error", message="search: offline")
        else:
            emit("results", query=q, tracks=[] if q == "khong co" else [song(q), song("khac")])
    elif cmd == "explore":
        if os.environ.get("VELA_FAKE_OFFLINE"):
            emit("error", message="explore: offline")
        else:
            emit("explore", picks=shelf(None, "", tracks=[song("p1"), song("p2")]), chart=shelf(None, "", tracks=[song("c1")]),
                 lists=[shelf("playlist", "l1")], artists=[shelf("artist", "a1")])
    elif cmd == "lyrics":
        if c["id"] == "hoiloi":
            emit("error", message="lyrics: offline")
        else:
            timed = c["id"] != "thuan"
            lines = [{"at": 0, "text": ""}, {"at": 10000, "text": c["title"]}, {"at": 20000, "text": f"{c['artist']} {c['seconds']}"}]
            emit("lyrics", id=c["id"], timed=timed, lines=[] if c["id"] == "nang" else lines if timed else [{"at": 0, "text": "thuần"}])
    elif cmd == "open":
        if c["id"] == "matmang":
            emit("error", message="open: offline")
        else:
            emit("page", id=c["id"], tracks=[song(c["kind"] + "1"), song("b2"), song("b3")])
    elif cmd == "radio":
        seq += 1
        emit("radio", id=c["id"], tracks=[] if c["id"] == "cuoi" else [song(c["id"]), song(f"tiep{seq}")])
    elif cmd == "play":
        track, paused, position = c["id"], False, c.get("at", 0)
        if track == "chet":
            sys.exit(1)
        tries += track == "dut"
        if track == "matmang" or track == "dut" and tries == 1 or track == "chan":
            emit("failed", id=track, reason="forbidden" if track == "chan" else "network")
            track = None
            return
        if track.startswith("hong"):
            emit("failed", id=track, reason="unavailable")
            track = None
            return
        left = RATE // 5 if track in ("ngan", "cuoi") else RATE * 200
        emit("started", id=track, seconds=200)
        emit("position", id=track, at=position, ms=position * 1000)
        if track != "nang":
            cover(track)
    elif cmd == "seek":
        emit("position", id=track, at=int(c["at"]), ms=int(c["at"] * 1000))
    elif cmd in ("pause", "resume"):
        paused = cmd == "pause"
    elif cmd == "stop":
        track = None


buf = b""
while True:
    sounding = track is not None and not paused
    r, w, _ = select.select([0], [1] if sounding else [], [])
    if r:
        data = os.read(0, 65536)
        if not data:
            break
        buf += data
        while b"\n" in buf:
            line, buf = buf.split(b"\n", 1)
            handle(json.loads(line))
    elif w:
        n = min(left, 480)
        os.write(1, (1000).to_bytes(2, "little") * n)
        left -= n
        if not left:
            done, track = track, None
            emit("ended", id=done)
