#!/usr/bin/env bash
# Ticket 27: nén data/wiki-vault/ (gồm .git, .obsidian) thành
# output/wiki-vault-backup-<ngày>.tar.gz. Chỉ đọc vault.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
vault="${WIKI_VAULT:-$repo_root/data/wiki-vault}"
day="$(date +%Y-%m-%d)"
archive="$repo_root/output/wiki-vault-backup-$day.tar.gz"

[[ -d "$vault" ]] || { echo "lỗi: không có thư mục $vault" >&2; exit 1; }
mkdir -p "$repo_root/output"

tar -czf "$archive" -C "$(dirname "$vault")" "$(basename "$vault")"
tar -tzf "$archive" >/dev/null || { echo "lỗi: archive không đọc được" >&2; exit 1; }

md_count="$(tar -tzf "$archive" | grep -c '\.md$' || true)"
size="$(du -h "$archive" | cut -f1)"
echo "Backup: $archive"
echo "Kích thước: $size · file .md: $md_count"
