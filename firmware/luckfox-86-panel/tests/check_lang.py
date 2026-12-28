#!/usr/bin/env python3
"""Soát bản dịch: chữ Việt trong mã mà lang_en.c hoặc assets/web/en.js chưa có, bản dịch thừa, sai %d %s."""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOKEN = re.compile(r'/\*.*?\*/|//[^\n]*|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'', re.S)
VIETNAMESE = re.compile(r"[À-ỹ]")
FORMAT = re.compile(r"%[-0-9.]*l*[a-z%]")
# Không hiện trên màn: nhật ký, câu trả lời cho trợ lý, dữ liệu mẫu, tiền tố của server. Thêm tool_*.c
SKIP = {"lang_en.c", "fonts.c", "hal_board.c", "device_tools.c", "demo.c", "demo_music.c", "protocol.c", "storage.c", "update.c", "drm_disp.c"}
# Tên riêng, câu tìm nhạc, và câu có nhánh riêng cho tiếng Anh ngay trong mã
ALLOWED = {
    "Hà Nội", "Hải Phòng", "Hạ Long", "Huế", "Đà Nẵng", "Đà Lạt", "Loa bếp", "Loa phòng ngủ", "Nhà mình", "Tiếng Việt", "Quán Cà Phê Free", "Nhà_Bên_Cạnh",
    "nhạc buổi sáng nhẹ nhàng", "%d giờ %d", "Tháng %d, %d", "%s, %d tháng %d", "Chào buổi sáng! Hôm nay là %s, ngày %d tháng %d, tức %s. ",
}
WIFI_LOG = re.compile(r"quét thụ động|--- |mốc lúc|ngay sau khi rớt|không tìm thấy mạng")      # tệp nhật ký Wi-Fi
bad = []


def strings(path):
    text = path.read_text()
    for m in TOKEN.finditer(text):
        if m.group()[0] != '"':
            continue
        line = text[text.rfind("\n", 0, m.start()) + 1:m.start()]
        yield m.group()[1:-1], "log_line(" in line or path.name == "wifi_events.c" and WIFI_LOG.search(m.group()) is not None, text.count("\n", 0, m.start()) + 1


table = {}
for m in re.finditer(r'\{ "((?:\\.|[^"\\])*)", "((?:\\.|[^"\\])*)"(?:, "((?:\\.|[^"\\])*)")? \}', (ROOT / "src/platform/lang_en.c").read_text()):
    vi, *en = m.groups()
    if vi in table:
        bad.append(f"trùng: {vi}")
    table[vi] = en
    for e in en:
        if e is not None and FORMAT.findall(e) != FORMAT.findall(vi):
            bad.append(f"sai tham số: {vi} -> {e}")

used = set()
for path in sorted((ROOT / "src").rglob("*.c")):
    for s, logged, line in strings(path) if path.name != "lang_en.c" else ():
        used.add(s)
        if path.name not in SKIP and not path.name.startswith("tool_") and not logged and VIETNAMESE.search(s) and s not in table and s not in ALLOWED:
            bad.append(f"chưa dịch: {path.relative_to(ROOT)}:{line}: {s}")
bad += [f"thừa: {vi}" for vi in table if vi not in used]
for rule in (("Rằm tháng %s", "Rằm"),):
    if not table[rule[0]][0].startswith(table[rule[1]][0]):
        bad.append(f"'{rule[0]}' phải bắt đầu bằng bản dịch của '{rule[1]}'")

web = ROOT / "assets/web"
known = set(re.findall(r'"((?:\\.|[^"\\])*)": ', (web / "en.js").read_text()))
script = [m.group()[1:-1] for m in TOKEN.finditer((web / "app.js").read_text()) if m.group()[0] == '"']
page = [s.strip().replace('"', '\\"') for s in re.findall(r">([^<>]+)<", (web / "index.html").read_text())]
bad += [f"trang web chưa dịch: {s}" for s in script + page if VIETNAMESE.search(s) and s not in known and s not in ALLOWED]
bad += [f"trang web thừa: {s}" for s in known if s not in script and s not in page and s != "Xem ảnh"]

print("\n".join(bad) or f"lang: {len(table)} câu, đủ")
sys.exit(bool(bad))
