#!/usr/bin/env bash
# Ticket 27: xuất schedule còn hiệu lực từ data/tasks-store/tasks.db (chỉ đọc).
# Ghi output/orchestrator-switch-export-<ngày>/schedules.{json,md}.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
db="${TASKS_DB:-$repo_root/data/tasks-store/tasks.db}"
day="$(date +%Y-%m-%d)"
out="$repo_root/output/orchestrator-switch-export-$day"

command -v sqlite3 >/dev/null || { echo "lỗi: thiếu lệnh sqlite3" >&2; exit 1; }
[[ -f "$db" ]] || { echo "lỗi: không có file $db" >&2; exit 1; }
mkdir -p "$out"

# Còn hiệu lực = pending, active, paused. Mốc thời gian lưu bằng mili giây.
where="status IN ('pending','active','paused')"
cols="id, schedule_kind AS kind, action_kind, cron_expr AS cron, due_at, \
datetime(due_at/1000,'unixepoch') AS due_at_utc, timezone, title, \
notes AS prompt, status, agent_id, \
datetime(next_run_at/1000,'unixepoch') AS next_run_utc"

sqlite3 -readonly -json "$db" "SELECT $cols FROM task_schedules WHERE $where ORDER BY created_at;" \
  >"$out/schedules.json"
[[ -s "$out/schedules.json" ]] || echo "[]" >"$out/schedules.json"

python3 -I - "$out/schedules.json" "$day" >"$out/schedules.md" <<'PY'
import json, sys
rows = json.load(open(sys.argv[1]))
print(f"# Schedule còn hiệu lực ({sys.argv[2]})\n")
for r in rows:
    print(f"## {r['title']}")
    print(f"- id: `{r['id']}` · trạng thái: {r['status']} · hành động: {r['action_kind']}"
          + (f" · agent: {r['agent_id']}" if r['agent_id'] else ""))
    if r['kind'] == 'cron':
        print(f"- cron: `{r['cron']}` ({r['timezone']})")
    else:
        print(f"- đến hạn (UTC): {r['due_at_utc']} ({r['timezone']})")
    print("- nội dung:")
    for line in (r['prompt'] or '').splitlines() or ['']:
        print(f"  > {line}")
    print()
PY

count="$(sqlite3 -readonly "$db" "SELECT count(*) FROM task_schedules WHERE $where;")"
echo "Đã xuất $count schedule vào $out"
