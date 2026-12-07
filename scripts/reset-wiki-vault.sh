#!/usr/bin/env bash
# Ticket 27: làm mới vault từ đầu. NGƯỜI VẬN HÀNH chạy, không phải agent.
# Dùng: scripts/reset-wiki-vault.sh --yes
# Xóa nội dung sources/, wiki/, SCHEMA.md bằng một commit mới (không force-push,
# không đổi lịch sử), rồi xóa index .wiki/.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
vault="${WIKI_VAULT:-$repo_root/data/wiki-vault}"
day="$(date +%Y-%m-%d)"
backup="$repo_root/output/wiki-vault-backup-$day.tar.gz"

die() { echo "lỗi: $*" >&2; exit 1; }

[[ "${1:-}" == "--yes" ]] || die "cần tham số --yes (script xóa nội dung vault)"
[[ -d "$vault/.git" ]] || die "$vault không phải repo git"
[[ -f "$backup" ]] || die "thiếu backup hôm nay: $backup (chạy scripts/backup-wiki-vault.sh)"

[[ -z "$(git -C "$vault" status --porcelain)" ]] || die "vault có thay đổi chưa commit"

# Khóa vault: thử lấy flock không chặn rồi nhả ngay (file khóa còn sau khi server dừng).
lock="$vault/.wiki.lock"
if [[ -e "$lock" ]]; then
  python3 -c '
import fcntl, sys
f = open(sys.argv[1], "a")
try:
    fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
except OSError:
    sys.exit(1)
' "$lock" || die "khóa vault $lock đang bị giữ (dừng server/app trước)"
fi

# Index nằm trong .gitignore thì mới xóa an toàn.
git -C "$vault" check-ignore -q .wiki/ || die ".wiki/ không nằm trong .gitignore của vault"

git -C "$vault" pull --ff-only
for p in sources wiki SCHEMA.md; do
  if [[ -n "$(git -C "$vault" ls-files -- "$p")" ]]; then
    git -C "$vault" rm -r -q -- "$p"
  fi
done
if git -C "$vault" diff --cached --quiet; then
  echo "Không có gì để xóa trong vault."
else
  git -C "$vault" commit -q -m "reset vault: làm mới từ đầu ($day)"
fi
git -C "$vault" push
# Thư mục rỗng còn sót (file không theo dõi đã bị chặn ở bước kiểm tra).
rm -rf "$vault/.wiki"

echo "Commit: $(git -C "$vault" rev-parse HEAD)"
