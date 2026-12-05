# /// script
# requires-python = ">=3.9,<3.14"
# dependencies = [
#   "capcut-tts-api @ git+https://github.com/K07VN/capcut-tts-api@7ab87fbd12cbafa60bea4a48903eddf42a939b07",
# ]
# ///
"""Đo tốc độ TTS và STT của thư viện capcut-tts-api.

Chạy:
    uv run benchmarks/capcut_speech/bench.py
    uv run benchmarks/capcut_speech/bench.py --runs 5 --stt-file path/to/audio.wav

TTS: create task -> poll -> download (đo từng pha và tổng).
STT: upload -> create task -> poll (đo từng pha và tổng).
File STT mặc định là chính file mp3 vừa tổng hợp ở lượt TTS đầu.
"""

import argparse
import statistics
import time
from pathlib import Path

from capcut_tts_api import CapCutClient
from capcut_tts_api.exceptions import CapCutTaskError

OUT_DIR = Path(__file__).resolve().parent / "out"
DEFAULT_TEXT = "Xin chào, đây là bài kiểm tra hiệu năng tổng hợp giọng nói tiếng Việt."
DONE = {"success", "succeed", "succeeded", "completed", "done"}


def poll(query, task, bind_id, interval, timeout):
    deadline = time.perf_counter() + timeout
    while time.perf_counter() < deadline:
        res = query(task["id"], task["token"], bind_id=bind_id)
        tasks = (res.get("data") or {}).get("tasks") or []
        status = str(tasks[0].get("status", "")).lower() if tasks else ""
        if status in DONE:
            return res
        if status in {"failed", "failure", "error"}:
            raise CapCutTaskError(f"task failed: {res}")
        time.sleep(interval)
    raise CapCutTaskError(f"task timed out after {timeout}s")


def first_task(res):
    tasks = (res.get("data") or {}).get("tasks") or []
    if not tasks:
        raise CapCutTaskError(f"no task returned: {res}")
    task = tasks[0]
    return task, task.get("bind_id") or (res.get("data") or {}).get("bind_id") or ""


def run_tts(client, text, voice, out_path, interval):
    t0 = time.perf_counter()
    task, bind_id = first_task(client.create_tts_task(text, voice=voice))
    t1 = time.perf_counter()
    done = poll(client.query_tts_task, task, bind_id, interval, 180)
    t2 = time.perf_counter()
    client.download_tts_audio(done, out_path)
    t3 = time.perf_counter()
    return {"create": t1 - t0, "wait": t2 - t1, "download": t3 - t2, "total": t3 - t0}


def run_stt(client, path, language, interval):
    t0 = time.perf_counter()
    up = client.upload_audio(path)
    t1 = time.perf_counter()
    task, bind_id = first_task(client.create_stt_task(
        audio_vid=up.vid, audio_md5=up.md5,
        duration_ms=up.duration_ms or 10000, language=language,
    ))
    t2 = time.perf_counter()
    done = poll(client.query_stt_task, task, bind_id, interval, 180)
    t3 = time.perf_counter()
    text = client.extract_subtitles(done).full_text
    timing = {"upload": t1 - t0, "create": t2 - t1, "wait": t3 - t2, "total": t3 - t0}
    return timing, text, up.duration_ms


def report(name, rows):
    print(f"\n== {name} ({len(rows)} lượt, giây) ==")
    for key in rows[0]:
        vals = [r[key] for r in rows]
        print(f"  {key:<9} min {min(vals):6.2f}  median {statistics.median(vals):6.2f}"
              f"  max {max(vals):6.2f}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--text", default=DEFAULT_TEXT)
    ap.add_argument("--voice", default="BV421_vivn_streaming")
    ap.add_argument("--language", default="vi-VN")
    ap.add_argument("--stt-file", type=Path, help="mặc định: mp3 do TTS vừa tạo")
    ap.add_argument("--poll-interval", type=float, default=0.25)
    args = ap.parse_args()

    OUT_DIR.mkdir(exist_ok=True)
    client = CapCutClient(timeout=60)

    print(f"TTS: voice={args.voice}, {len(args.text)} ký tự")
    tts_rows = []
    for i in range(args.runs):
        out = OUT_DIR / f"tts_{i}.mp3"
        r = run_tts(client, args.text, args.voice, out, args.poll_interval)
        tts_rows.append(r)
        print(f"  lượt {i + 1}: total {r['total']:.2f}s, {out.stat().st_size} bytes")
    report("TTS", tts_rows)

    stt_file = args.stt_file or OUT_DIR / "tts_0.mp3"
    print(f"\nSTT: file={stt_file}, language={args.language}")
    stt_rows = []
    for i in range(args.runs):
        r, text, dur_ms = run_stt(client, stt_file, args.language, args.poll_interval)
        stt_rows.append(r)
        rtf = r["total"] / (dur_ms / 1000) if dur_ms else float("nan")
        print(f"  lượt {i + 1}: total {r['total']:.2f}s, audio {dur_ms} ms, RTF {rtf:.2f}")
        print(f"    -> {text!r}")
    report("STT", stt_rows)


if __name__ == "__main__":
    main()
