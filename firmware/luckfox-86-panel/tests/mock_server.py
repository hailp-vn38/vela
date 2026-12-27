#!/usr/bin/env python3
"""Server giả cho Voice Protocol V1 (chỉ dùng thư viện chuẩn): kiểm tra firmware mà không cần vela-server.
Phát lại chính tiếng vừa nói. Device-Id "denied" → 403, "code" → mã đăng ký,
"claim"/"wsclaim" → lần đầu đưa mã qua OTA / qua phiên thoại, lần sau đã được nhận,
"slow" → kết nối chậm và tiếng nói lúc đó phải còn đủ, gửi dần; "mute" → không bao giờ trả lời,
"tools" → hỏi danh sách tool rồi gọi một tool, "noread" → từ chối direct_speech,
"read" → bắt lỗi nếu nhờ đọc hai lời trong một giây; lời có chữ "dài" thì đọc mãi tới khi bị ngắt.
GET /voice/news và /voice/news/photos/<id>: năm tin mẫu; ảnh 404 thì không có.
Thoát mã 1 nếu client vi phạm giao thức.  Dùng: mock_server.py [cổng]"""
import base64, hashlib, json, os, socketserver, struct, sys, time

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 8000
FRAMES_PER_TURN = 12
# Thiết bị "update"/"badsum" được mời cài bản này; "badsum" nhận mã kiểm tra sai
FIRMWARE = {"app": b"app" * 50000, "music": b"mus" * 100000}
sha = {k: hashlib.sha256(v).hexdigest() for k, v in FIRMWARE.items()}
BUILD = hashlib.sha256("".join("%s %s\n" % kv for kv in sorted(sha.items())).encode()).hexdigest()
seen = set()              # thiết bị "claim"/"wsclaim" đã được đưa mã


def violation(why):
    print("VIOLATION:", why, flush=True)
    os._exit(1)


class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        line = self.rfile.readline().decode()
        if not line:
            return            # tiến trình test thoát khi vừa mở kết nối
        headers = {}
        while (h := self.rfile.readline().decode().strip()):
            k, v = h.split(":", 1)
            headers[k.lower()] = v.strip()
        device = headers.get("device-id")
        if not device or not headers.get("client-id"):
            violation("thiếu Device-Id/Client-Id")
        if line.startswith("POST /voice/ota/ "):
            json.loads(self.rfile.read(int(headers["content-length"])))
            self.ota(device)
        elif line.startswith("GET /voice/v1/ "):
            if headers.get("protocol-version") != "1" or headers.get("authorization") != "Bearer secret":
                violation("header WebSocket sai: %r" % headers)
            accept = base64.b64encode(hashlib.sha1(
                (headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
            self.wfile.write(("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                              "Sec-WebSocket-Accept: %s\r\n\r\n" % accept).encode())
            self.voice(device)
        elif line.startswith("GET /voice/firmware/"):
            self.reply(FIRMWARE[line.split()[1].rsplit("/", 1)[1]])
        elif line.startswith("GET /voice/news"):
            self.news(device, line.split()[1])
        else:
            violation("request lạ: " + line)

    def news(self, device, path):
        status, body = "200 OK", b""
        if device == "denied":
            status = "403 Forbidden"
        elif path == "/voice/news":
            items = [{"id": i, "title": "Tin %d" % i, "source": "Báo", "summary": "Tóm tắt.", "published_at": 100 - i,
                      "discovered_at": 100, "has_image": True} for i in range(1, 6)]
            body = json.dumps({"fetched_at": 100, "topics": [{"slug": "a", "name": "Chủ đề", "items": items}]}).encode()
        elif path.endswith("/404"):
            status = "404 Not Found"
        else:
            body = bytes([int(path.rsplit("/", 1)[1]), 0, 255]) * (720 * 316)
        self.wfile.write(("HTTP/1.1 %s\r\nContent-Length: %d\r\n\r\n" % (status, len(body))).encode() + body)

    def ota(self, device):
        if device == "slow":
            time.sleep(0.4)
        status, body = "200 OK", {"server_time": {"timestamp": 0}, "firmware": {"version": "", "url": ""}}
        if device == "denied":
            status, body = "403 Forbidden", {"error": "device_not_admitted"}
        elif device == "code" or (device == "claim" and device not in seen):
            seen.add(device)
            body["activation"] = {"code": "123456", "challenge": "x", "timeout_ms": 30000}
        else:
            body["websocket"] = {"url": "ws://127.0.0.1:%d/voice/v1/" % PORT, "token": "secret"}
        if device in ("update", "badsum"):
            body["firmware"] = {"version": "9", "url": "", "force": 1, "build_id": BUILD, "files": [
                {"kind": k, "url": "http://127.0.0.1:%d/voice/firmware/t/%s" % (PORT, k), "size": len(v),
                 "sha256": sha[k] if device == "update" else "0" * 64} for k, v in FIRMWARE.items()]}
        self.reply(json.dumps(body).encode(), status)

    def reply(self, data, status="200 OK"):
        self.wfile.write(("HTTP/1.1 %s\r\nContent-Length: %d\r\n\r\n" % (status, len(data))).encode() + data)

    def recv(self):
        h = self.rfile.read(2)
        if len(h) < 2:
            return 8, b""
        if not h[1] & 0x80:
            violation("khung client không che")
        n = h[1] & 0x7F
        if n == 126:
            n = struct.unpack(">H", self.rfile.read(2))[0]
        mask, data = self.rfile.read(4), self.rfile.read(n)
        return h[0] & 15, bytes(b ^ mask[i & 3] for i, b in enumerate(data))

    def send(self, op, data):
        n = len(data)
        head = bytes([0x80 | op, n]) if n < 126 else bytes([0x80 | op, 126]) + struct.pack(">H", n)
        self.wfile.write(head + data)

    def text(self, **m):
        self.send(1, json.dumps(m, ensure_ascii=False).encode())

    def rpc(self, id, method, params):
        self.text(type="mcp", session_id='s"1', payload={"jsonrpc": "2.0", "id": id, "method": method, "params": params})

    def mcp(self, p):
        if p["jsonrpc"] != "2.0" or "result" not in p:
            violation("phản hồi MCP sai: %r" % p)
        r = p["result"]
        if p["id"] == 1:
            self.rpc(2, "tools/list", {})
        elif p["id"] == 2:
            if [t["name"] for t in r["tools"]] != ["self.test"]:
                violation("danh sách tool sai: %r" % r)
            self.rpc(3, "tools/call", {"name": "self.test", "arguments": {"n": 5}})
        elif r != {"content": [{"type": "text", "text": "Đã xong \"5\"."}], "isError": False}:
            violation("kết quả tool sai: %r" % r)
        else:
            self.text(type="stt", session_id='s"1', text="tool ok")

    def voice(self, device):
        slow = device == "slow"
        frames_per_turn = {"slow": 40, "mute": 10**9}.get(device, FRAMES_PER_TURN)
        op, data = self.recv()
        hello = json.loads(data)
        if op != 1 or hello["type"] != "hello" or hello["audio_params"]["sample_rate"] != 16000:
            violation("hello sai")
        self.text(type="hello", transport="websocket", session_id='s"1')
        if device == "wsclaim" and device not in seen:
            seen.add(device)
            self.text(type="stt", session_id='s"1', text="Mã kết nối: 654321. Mở web, chọn Agent → Thêm thiết bị và nhập mã này.")
            time.sleep(1)
            self.send(8, struct.pack(">H", 1000))
            return
        if device == "tools":
            self.rpc(1, "initialize", {"protocolVersion": "2024-11-05", "capabilities": {}})
        listening, heard, turn, speaking, said = False, [], 0, False, 0
        while True:
            op, data = self.recv()
            if op == 8:
                return
            if op == 2:
                if speaking:            # gói gửi trước khi client nhận tts:start thì được, sau đó thì không
                    late += 1
                    if late > (40 if slow else 4):
                        violation("client vẫn gửi micro khi server đang đọc")
                elif listening:
                    heard.append(data)
                    times.append(time.monotonic())
            elif op == 1:
                m = json.loads(data)
                if m["session_id"] != 's"1':
                    violation("session_id sai")
                if m["type"] == "abort":
                    print("abort", flush=True)
                    self.text(type="tts", state="stop", session_id='s"1')
                elif m["type"] == "listen" and m["state"] == "start" and m["mode"] == "auto":
                    print("listen", flush=True)
                    listening, speaking, heard, times = True, False, [], []
                elif m["type"] == "direct_speech":
                    if not hello["features"].get("direct_tts") or listening:
                        violation("direct_speech khi chưa khai báo hoặc đang nghe")
                    about = {"session_id": 's"1', "request_id": m["request_id"], "source": "client_direct"}
                    if device == "noread":
                        time.sleep(0.2)
                        self.text(type="tts", state="result", outcome="rejected", reason="tts_unavailable", **about)
                        continue
                    if device == "read":
                        if time.monotonic() - said < 1:
                            violation("nhờ đọc hai lời trong một giây")
                        said = time.monotonic()
                        time.sleep(0.3)
                    self.text(type="tts", state="start", **about)
                    self.text(type="tts", state="sentence_start", text=m["text"], **about)
                    if device == "read" and "dài" in m["text"]:
                        continue
                    for _ in range(30):
                        self.send(2, b"\xf8\xff\xfe")        # gói Opus 20 ms im lặng
                    self.text(type="tts", state="stop", **about)
                elif m["type"] == "mcp" and device == "tools":
                    self.mcp(m["payload"])
                else:
                    violation("message lạ: %r" % m)
            if listening and len(heard) >= frames_per_turn:
                if slow and turn == 0:
                    loud = sum(len(p) > 40 for p in heard)
                    if loud < 18:
                        violation("mất tiếng nói lúc kết nối: còn %d/20 khung" % loud)
                    if times[31] - times[0] < 0.02:
                        violation("gửi dồn 32 gói trong %.3f s" % (times[31] - times[0]))
                listening, speaking, late, turn = False, True, 0, turn + 1
                self.text(type="stt", session_id='s"1', text="Câu hỏi %d" % turn)
                if turn == 1:                        # lời của LLM: đoạn đầu tới trước tts:start
                    self.text(type="llm", session_id='s"1', text="Trả lời")
                    self.text(type="tts", session_id='s"1', state="start")
                    self.text(type="llm", session_id='s"1', text="%d." % turn)
                else:                                # đọc thẳng: cả câu trong sentence_start
                    self.text(type="tts", session_id='s"1', state="start")
                    self.text(type="tts", session_id='s"1', state="sentence_start", text="Trả lời %d." % turn)
                for _ in range(1 if turn == 1 and not slow else 4):
                    for p in heard:
                        self.send(2, p)
                if turn == 1 and not slow:           # lượt 2 để ngỏ cho client ngắt lời
                    self.text(type="tts", session_id='s"1', state="stop")


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = daemon_threads = True


Server(("127.0.0.1", PORT), Handler).serve_forever()
