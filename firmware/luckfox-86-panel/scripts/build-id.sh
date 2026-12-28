#!/bin/sh
# In mã bản build của các file trong thư mục $1. Server tính y như vậy (crates/vela-server/src/services/firmware/store.rs).
set -e
if command -v sha256sum >/dev/null; then sum() { sha256sum | cut -d' ' -f1; }; else sum() { shasum -a 256 | cut -d' ' -f1; }; fi
{
  echo "app $(sum < "$1/vela-panel")"
  if [ -f "$1/music-player" ]; then echo "music $(sum < "$1/music-player")"; fi
} | sum
