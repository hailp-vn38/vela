#!/usr/bin/env python3
"""Open-Meteo giả cho chup-sim.sh: 22/12/2026 trở đi, mưa từ 15 đến 19 giờ mỗi ngày chẵn. Dùng: thoi-tiet-gia.py <cổng>, rồi VELA_METEO=127.0.0.1:<cổng>"""
import json, socket, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

START, DAY = 1797872400, 86400                # 0 giờ ngày 22/12/2026, giờ Việt Nam
TEMP = [18, 18, 17, 17, 17, 17, 18, 19, 21, 23, 24, 25, 26, 27, 27, 26, 24, 22, 21, 20, 20, 19, 19, 18]
CODE = [2, 63, 3, 2, 61, 1, 0, 3]
HOT = [27, 25, 26, 28, 24, 26, 29, 27]

def hours(f):
    return [f(d, h) for d in range(8) for h in range(24)]

def rain(d, h):
    return d % 2 == 0 and 15 <= h <= 18

REPLY = json.dumps({
    "utc_offset_seconds": 25200,
    "hourly": {
        "time": hours(lambda d, h: START + d * DAY + h * 3600),
        "temperature_2m": hours(lambda d, h: TEMP[h] + HOT[d] - 27),
        "apparent_temperature": hours(lambda d, h: TEMP[h] + HOT[d] - 26),
        "relative_humidity_2m": hours(lambda d, h: 88 if rain(d, h) else 64),
        "wind_speed_10m": hours(lambda d, h: 6 + h % 5),
        "precipitation_probability": hours(lambda d, h: 80 if rain(d, h) else 10),
        "weather_code": hours(lambda d, h: 61 if rain(d, h) else 2 if h < 12 else 3)},
    "daily": {
        "temperature_2m_max": HOT, "temperature_2m_min": [t - 10 for t in HOT], "weather_code": CODE,
        "precipitation_probability_max": [80 if c > 50 else 10 for c in CODE],
        "sunrise": [START + d * DAY + 6 * 3600 + 1800 for d in range(8)],
        "sunset": [START + d * DAY + 17 * 3600 + 1200 for d in range(8)]}}).encode()

class Reply(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Length", str(len(REPLY)))
        self.end_headers()
        self.wfile.write(REPLY)

    def log_message(self, *a):
        pass

mute = socket.create_server(("127.0.0.1", int(sys.argv[1]) + 2))        # nhận kết nối mà không trả lời: màn "Đang lấy tin"
HTTPServer(("127.0.0.1", int(sys.argv[1])), Reply).serve_forever()
